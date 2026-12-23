// Command blacksmith is a small bot for rooms, a remake of the XMPP bot whose author wrote this
// protocol: https://github.com/alkorgun/blacksmith-2
//
//	JMPP_PASSWORD=… go run ./examples/blacksmith -user smith@example.org -room '#talks@example.org'
package main

import (
	"context"
	"errors"
	"flag"
	"os"
	"os/signal"
	"strings"
	"syscall"
	"time"

	jmpp "github.com/alkorgun/jmpp/client"
)

const (
	prodName = "BlackSmith mark.3"
	fullName = "HellDev's " + prodName + " (https://github.com/alkorgun/jmpp)"

	retryPause = 30 * time.Second
)

var errFallen = errors.New("All of the clients now fallen!") //nolint:revive,staticcheck // a classic

// interrupt is a reason to leave that is not a failure.
type interrupt string

func (i interrupt) Error() string { return string(i) }

func main() {
	b := newBot(newConsole(os.Stdout))
	flag.StringVar(&b.server, "server", "", "base `URL` of the server; found by the domain of the user if empty")
	flag.StringVar(&b.user, "user", "", "`address` of the bot; the password is in JMPP_PASSWORD")
	flag.Func("room", "`address` of a room to join; may be repeated", func(room string) error {
		b.rooms = append(b.rooms, room)
		return nil
	})
	flag.Parse()
	if b.user == "" {
		flag.Usage()
		os.Exit(2)
	}

	ctx, cancel := context.WithCancelCause(context.Background())
	signals := make(chan os.Signal, 1)
	signal.Notify(signals, os.Interrupt, syscall.SIGTERM)
	go func() {
		if <-signals == os.Interrupt {
			cancel(interrupt("Interrupt (Ctrl+C)"))
		} else {
			cancel(interrupt("Got ~SIGTERM"))
		}
		signal.Stop(signals) // the second one kills
	}()

	err := b.live(ctx, os.Getenv("JMPP_PASSWORD"))
	if ctx.Err() != nil {
		err = context.Cause(ctx)
	}
	b.print(red, "\n\n%v", err)
	var asked interrupt
	if !errors.As(err, &asked) {
		os.Exit(1)
	}
}

// live goes through the whole life of the bot and returns the cause of death.
func (b *bot) live(ctx context.Context, password string) error {
	b.print(green, "\n\n%s\n\n", fullName)
	b.loadExpansions(expansions)
	for {
		err := b.connect(ctx, password)
		if err == nil {
			break
		}
		var refusal *jmpp.Error
		if errors.As(err, &refusal) && !refusal.Transient() {
			return errFallen
		}
		if ctx.Err() == nil {
			b.print(yellow, "\nI'll retry later...")
		}
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-time.After(retryPause):
		}
	}
	defer func() {
		ctx, cancel := context.WithTimeout(context.WithoutCancel(ctx), 5*time.Second)
		defer cancel()
		_ = b.client.Logout(ctx)
	}()
	b.print(green, "\n\nYahoo! I am online!")
	b.joinRooms(ctx)
	b.print(green, "\n\n%s is ready to serve!\n\n", prodName)
	return b.client.Listen(ctx, func(s jmpp.Stanza) { b.handle(ctx, s) })
}

func (b *bot) connect(ctx context.Context, password string) error {
	server := b.server
	if server == "" {
		_, server, _ = strings.Cut(b.user, "@")
	}
	b.print(blue, "\n\n'%s' connecting...", b.user)
	client, err := jmpp.Discover(ctx, server)
	if err != nil {
		if ctx.Err() == nil {
			b.print(red, "\n'%s' can't connect to '%s'.\n\t%v", b.user, server, err)
		}
		return err
	}
	if strings.HasPrefix(client.API, "https://") {
		b.print(green, "\n'%s' was successfully connected!", b.user)
	} else {
		b.print(yellow, "\n'%s' was connected, but a connection isn't secure.", b.user)
	}
	b.print(blue, "\n'%s' using - '%s'", b.user, client.API)

	b.print(blue, "\n'%s' authenticating, wait...", b.user)
	session, err := client.Login(ctx, b.user, password, "blacksmith")
	if err != nil {
		if ctx.Err() == nil {
			b.print(red, "\nCan't authenticate '%s'!\n\t%v", b.user, err)
		}
		return err
	}
	b.client, b.address = client, session.Address
	b.print(green, "\n'%s' was successfully authenticated!", b.address)
	return nil
}

func (b *bot) joinRooms(ctx context.Context) {
	b.print(blue, "\n\nThere are %d rooms in the list...", len(b.rooms))
	for _, room := range b.rooms {
		if _, err := b.client.Set(ctx, "jmpp:room#join", room, jmpp.Data{"nick": nick}); err != nil {
			b.fail("\n%s can't join %s!\n\t%v", b.address, room, err)
			continue
		}
		b.joined++
		b.print(green, "\n%s joined %s;", b.address, room)
	}
}
