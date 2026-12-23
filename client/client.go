// Package jmpp is a client for JMPP, a federated messaging protocol over HTTP and JSON.
//
//	client, err := jmpp.Discover(ctx, "example.org")
//	session, err := client.Login(ctx, "alice", "password", "my bot")
//	_, err = client.Say(ctx, "bob@example.org", "Hello from the hell!")
//	err = client.Listen(ctx, func(s jmpp.Stanza) { … })
package jmpp

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"strconv"
	"strings"
	"time"
)

const (
	maxAnswer = 16 << 20
	maxEvent  = 4 << 20
	// The server sends something at least every 30 seconds.
	silence = time.Minute
)

// Client talks to one server on behalf of one account. It is safe for concurrent use once it is
// logged in.
type Client struct {
	// API is the base URL of the API, /jmpp/v1 included.
	API string
	// Token of the session. Login and Register set it.
	Token string
	// Header is added to every request.
	Header http.Header
	// HTTP defaults to http.DefaultClient. It must not have a timeout, as streams do not end.
	HTTP *http.Client
}

// Info is the discovery document of a server.
type Info struct {
	Domain       string   `json:"domain"`
	API          string   `json:"api"`
	Versions     []string `json:"versions"`
	Registration bool     `json:"registration"`
	Limits       struct {
		Stanza int64 `json:"stanza"`
		File   int64 `json:"file"`
	} `json:"limits"`
}

// Session is what logging in results in.
type Session struct {
	Address string `json:"address"`
	Session string `json:"session"`
	Token   string `json:"token"`
}

// File describes an uploaded file the way messages refer to it.
type File struct {
	URL  string `json:"url"`
	Name string `json:"name"`
	Mime string `json:"mime"`
	Size int64  `json:"size"`
	Hash string `json:"hash,omitempty"`
}

// Discover finds the server of a domain. Given a URL, it asks that server.
func Discover(ctx context.Context, domain string) (*Client, error) {
	if !strings.Contains(domain, "://") {
		domain = "https://" + domain
	}
	info, err := FetchInfo(ctx, nil, domain)
	if err != nil {
		return nil, err
	}
	return &Client{API: info.API}, nil
}

// FetchInfo gets the discovery document from the server at the base URL.
func FetchInfo(ctx context.Context, client *http.Client, base string) (Info, error) {
	var info Info
	c := Client{API: strings.TrimSuffix(base, "/"), HTTP: client}
	err := c.do(ctx, http.MethodGet, "/.well-known/jmpp", nil, &info)
	return info, err
}

func (c *Client) http() *http.Client {
	if c.HTTP != nil {
		return c.HTTP
	}
	return http.DefaultClient
}

func (c *Client) request(ctx context.Context, method, url string, body io.Reader) (*http.Request, error) {
	request, err := http.NewRequestWithContext(ctx, method, url, body)
	if err != nil {
		return nil, err
	}
	for name, values := range c.Header {
		request.Header[name] = values
	}
	if c.Token != "" {
		request.Header.Set("Authorization", "Bearer "+c.Token)
	}
	return request, nil
}

func (c *Client) do(ctx context.Context, method, path string, in, out any) error {
	var body io.Reader
	if in != nil {
		raw, err := json.Marshal(in)
		if err != nil {
			return err
		}
		body = bytes.NewReader(raw)
	}
	request, err := c.request(ctx, method, c.API+path, body)
	if err != nil {
		return err
	}
	if in != nil {
		request.Header.Set("Content-Type", "application/json")
	}
	return c.finish(request, out)
}

func (c *Client) finish(request *http.Request, out any) error {
	response, err := c.http().Do(request)
	if err != nil {
		return err
	}
	defer response.Body.Close()
	if response.StatusCode >= 300 {
		return readError(response)
	}
	if out == nil {
		return nil
	}
	return json.NewDecoder(io.LimitReader(response.Body, maxAnswer)).Decode(out)
}

func readError(response *http.Response) error {
	var stanza struct {
		Data Error `json:"data"`
	}
	err := json.NewDecoder(io.LimitReader(response.Body, maxAnswer)).Decode(&stanza)
	if err != nil || stanza.Data.Code == 0 {
		return &Error{Code: response.StatusCode, Reason: "http", Text: response.Status}
	}
	return &stanza.Data
}

// Login opens a session. The resource is what the device calls itself.
func (c *Client) Login(ctx context.Context, user, password, resource string) (Session, error) {
	return c.open(ctx, "/sessions", user, password, resource)
}

// Register creates an account and opens a session.
func (c *Client) Register(ctx context.Context, user, password, resource string) (Session, error) {
	return c.open(ctx, "/accounts", user, password, resource)
}

func (c *Client) open(ctx context.Context, path, user, password, resource string) (Session, error) {
	var session Session
	credentials := map[string]string{"user": user, "password": password, "resource": resource}
	err := c.do(ctx, http.MethodPost, path, credentials, &session)
	if err == nil {
		c.Token = session.Token
	}
	return session, err
}

// Logout closes the session.
func (c *Client) Logout(ctx context.Context) error {
	return c.do(ctx, http.MethodDelete, "/sessions/current", nil, nil)
}

// Send sends a stanza and returns the answer. It fills in a missing ID. Error stanzas are returned
// as *Error. To repeat a stanza after a network failure, send it with the same ID.
func (c *Client) Send(ctx context.Context, stanza Stanza) (Stanza, error) {
	if stanza.ID == "" {
		stanza.ID = NewID()
	}
	if stanza.Data == nil {
		stanza.Data = Data{}
	}
	var answer Stanza
	err := c.do(ctx, http.MethodPost, "/stanzas", stanza, &answer)
	return answer, err
}

// Say sends a text to an account or a room.
func (c *Client) Say(ctx context.Context, target, text string) (Stanza, error) {
	return c.Send(ctx, Stanza{
		Type: Message, Struct: "jmpp:message", Target: target, Data: Data{"this": text},
	})
}

// Get asks for something. An empty target is one's own account.
func (c *Client) Get(ctx context.Context, name, target string, data Data) (Stanza, error) {
	return c.ask(ctx, "get", name, target, data)
}

// Set changes something.
func (c *Client) Set(ctx context.Context, name, target string, data Data) (Stanza, error) {
	return c.ask(ctx, "set", name, target, data)
}

func (c *Client) ask(ctx context.Context, kind, name, target string, data Data) (Stanza, error) {
	filled := Data{"type": kind}
	for key, value := range data {
		if key != "type" {
			filled[key] = value
		}
	}
	return c.Send(ctx, Stanza{Type: IQ, Struct: name, Target: target, Data: filled})
}

// Upload stores a file on the server. The purpose is "file" or "avatar". The size must be exact.
func (c *Client) Upload(ctx context.Context, purpose, name, mime string, size int64, content io.Reader) (File, error) {
	answer, err := c.Send(ctx, Stanza{Type: Bin, Struct: "jmpp:bin:send#request", Data: Data{
		"type": purpose, "name": name, "mime": mime, "size": size,
	}})
	if err != nil {
		return File{}, err
	}
	// The slot has a public address, but the server may be closer than that.
	url := answer.Data.Text("url")
	if at := strings.LastIndex(url, "/files/"); at >= 0 {
		url = c.API + url[at:]
	}
	request, err := c.request(ctx, http.MethodPut, url, io.NopCloser(io.LimitReader(content, size)))
	if err != nil {
		return File{}, err
	}
	request.ContentLength = size
	request.Header.Set("Authorization", "Bearer "+answer.Data.Text("token"))
	var file File
	err = c.finish(request, &file)
	return file, err
}

// Listen passes everything that arrives to the handler, one stanza at a time, starting now. It
// reconnects and resumes on its own, so that no durable stanza is lost. It returns when the context
// is done or the session is over.
func (c *Client) Listen(ctx context.Context, handler func(Stanza)) error {
	var position *uint64
	pause := time.Second
	for {
		started := time.Now()
		err := c.listen(ctx, &position, handler)
		if ctx.Err() != nil {
			return ctx.Err()
		}
		var refusal *Error
		if errors.As(err, &refusal) && !refusal.Transient() {
			return err
		}
		if time.Since(started) > time.Minute {
			pause = time.Second
		}
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-time.After(pause):
		}
		pause = min(2*pause, time.Minute)
	}
}

func (c *Client) listen(ctx context.Context, position **uint64, handler func(Stanza)) error {
	ctx, cancel := context.WithCancel(ctx)
	defer cancel()
	request, err := c.request(ctx, http.MethodGet, c.API+"/stream", nil)
	if err != nil {
		return err
	}
	request.Header.Set("Accept", "text/event-stream")
	if *position != nil {
		request.Header.Set("Last-Event-ID", strconv.FormatUint(**position, 10))
	}
	response, err := c.http().Do(request)
	if err != nil {
		return err
	}
	defer response.Body.Close()
	if response.StatusCode != http.StatusOK {
		return readError(response)
	}
	watchdog := time.AfterFunc(silence, cancel)
	defer watchdog.Stop()
	lines := bufio.NewScanner(response.Body)
	lines.Buffer(nil, maxEvent)
	for lines.Scan() {
		watchdog.Reset(silence)
		data, found := bytes.CutPrefix(lines.Bytes(), []byte("data:"))
		if !found {
			continue
		}
		var stanza Stanza
		if err := json.Unmarshal(data, &stanza); err != nil {
			return fmt.Errorf("jmpp: malformed stanza: %w", err)
		}
		watchdog.Stop() // the handler may take its time
		handler(stanza)
		watchdog.Reset(silence)
		if stanza.Seq > 0 || stanza.Struct == "jmpp:service#ready" {
			seq := stanza.Seq
			*position = &seq
		}
	}
	if err := lines.Err(); err != nil {
		return err
	}
	return io.ErrUnexpectedEOF
}
