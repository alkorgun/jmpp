package main

import (
	"fmt"
	"io"
	"os"
	"strings"
	"time"
)

type color string

const (
	yellow color = "\x1b[33m"
	red    color = "\x1b[31;1m"
	green  color = "\x1b[32m"
	blue   color = "\x1b[34;1m"

	noColor = "\x1b[0m"
)

type console struct {
	out    io.Writer
	colors bool
}

// newConsole colours the output if it goes to a terminal, unless told not to: https://no-color.org
func newConsole(file *os.File) console {
	info, err := file.Stat()
	terminal := err == nil && info.Mode()&os.ModeCharDevice != 0
	return console{file, terminal && os.Getenv("NO_COLOR") == "" && os.Getenv("TERM") != "dumb"}
}

func (c console) print(shade color, format string, args ...any) {
	text := fmt.Sprintf(format, args...)
	if c.colors {
		text = string(shade) + text + noColor
	}
	_, _ = fmt.Fprintln(c.out, text)
}

// spell writes a duration the way people say it: 2 Hours 1 Minute 5 Seconds.
func spell(d time.Duration) string {
	rest := int64(d / time.Second)
	var words []string
	for _, unit := range []struct {
		name    string
		seconds int64
	}{{"Day", 86400}, {"Hour", 3600}, {"Minute", 60}, {"Second", 1}} {
		n := rest / unit.seconds
		rest %= unit.seconds
		if n == 1 {
			words = append(words, "1 "+unit.name)
		} else if n > 1 {
			words = append(words, fmt.Sprintf("%d %ss", n, unit.name))
		}
	}
	if words == nil {
		return "0 Seconds"
	}
	return strings.Join(words, " ")
}
