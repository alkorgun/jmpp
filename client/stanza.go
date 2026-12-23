package jmpp

import (
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"time"
)

// Types of stanzas.
const (
	Message      = "message"
	Presence     = "presence"
	IQ           = "iq"
	Bin          = "bin"
	Service      = "service"
	Notification = "notification"
	ErrorType    = "error"
)

// Data is the content of a stanza. Its structure is named by Stanza.Struct.
type Data map[string]any

// Text returns a field that holds a string, or an empty one.
func (d Data) Text(key string) string {
	text, _ := d[key].(string)
	return text
}

// Stanza is the only envelope of the protocol.
type Stanza struct {
	ID     string `json:"id"`
	Type   string `json:"type"`
	Struct string `json:"struct"`
	Source string `json:"source,omitempty"`
	Target string `json:"target,omitempty"`
	Time   string `json:"time,omitempty"`
	Seq    uint64 `json:"seq,omitempty"`
	Data   Data   `json:"data"`
	State  Data   `json:"state,omitempty"`
}

// Author returns who wrote the stanza. Rooms speak for their members and name them.
func (s Stanza) Author() string {
	if IsRoom(s.Source) {
		return s.Data.Text("author")
	}
	return s.Source
}

// This decodes the outcome of a request into v.
func (s Stanza) This(v any) error {
	raw, err := json.Marshal(s.Data["this"])
	if err != nil {
		return err
	}
	return json.Unmarshal(raw, v)
}

// IsRoom tells whether the address is that of a room.
func IsRoom(address string) bool {
	return len(address) > 0 && address[0] == '#'
}

// NewID returns a UUIDv7.
func NewID() string {
	var id [16]byte
	_, _ = rand.Read(id[:]) // never fails since Go 1.24
	ms := uint64(time.Now().UnixMilli())
	for i := range 6 {
		id[i] = byte(ms >> (40 - 8*i))
	}
	id[6] = id[6]&0x0f | 0x70
	id[8] = id[8]&0x3f | 0x80
	h := hex.EncodeToString(id[:])
	return h[:8] + "-" + h[8:12] + "-" + h[12:16] + "-" + h[16:20] + "-" + h[20:]
}

// Error is an error stanza as a Go error.
type Error struct {
	Code   int    `json:"code"`
	Reason string `json:"reason"`
	Text   string `json:"text"`
}

func (e *Error) Error() string {
	return fmt.Sprintf("jmpp: %s (%d %s)", e.Text, e.Code, e.Reason)
}

// Transient tells whether the same request may succeed later.
func (e *Error) Transient() bool {
	return e.Code == 429 || e.Code >= 500 && e.Code != 501
}
