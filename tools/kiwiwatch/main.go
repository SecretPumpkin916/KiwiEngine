// kiwiwatch -- Kiwi's little sentinel.
//
// It does the one job Rust is reluctant to do: sit still for hours and watch
// whether files changed.
//
// Why this part is Go:
//   - no build-time dependencies, so no waiting on cargo to fetch anything;
//   - it is its own process, so a file change restarts the game, not the watcher;
//   - the standard library is enough: one binary, no node_modules baggage.
//
// Usage:
//   kiwiwatch --root ../.. -- cargo run -p first-game
//
// Edit a .kiwi / .kiwiwarp / .kiwistar / .rs / .toml file -> kill the old
// process -> start a new one.

package main

import (
	"crypto/sha1"
	"encoding/hex"
	"flag"
	"fmt"
	"io/fs"
	"os"
	"os/exec"
	"os/signal"
	"path/filepath"
	"strings"
	"syscall"
	"time"
)

var watchExt = map[string]bool{
	".rs": true, ".toml": true, ".world": true, ".rule": true, ".kiwi": true,
}

var skipDir = map[string]bool{
	".git": true, "target": true, "node_modules": true, ".workbuddy": true, "dist": true,
}

func main() {
	root := flag.String("root", ".", "directory to watch")
	every := flag.Duration("every", 400*time.Millisecond, "how often to look")
	quiet := flag.Bool("quiet", false, "less chatter")
	flag.Parse()

	args := flag.Args()
	if len(args) == 0 {
		fmt.Println("usage: kiwiwatch --root ../.. -- cargo run -p first-game")
		os.Exit(2)
	}

	abs, err := filepath.Abs(*root)
	if err != nil {
		fail("bad path: %v", err)
	}

	if !*quiet {
		fmt.Printf("kiwiwatch watching %s\n", abs)
		fmt.Printf("   command  %s\n", strings.Join(args, " "))
	}

	last := scan(abs)

	var child *exec.Cmd
	start := func() {
		child = exec.Command(args[0], args[1:]...)
		child.Stdout = os.Stdout
		child.Stderr = os.Stderr
		child.Stdin = os.Stdin
		// Its own process group, so grandchildren can be reaped with it.
		child.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
		if err := child.Start(); err != nil {
			fmt.Printf("x cannot start: %v\n", err)
			return
		}
		if !*quiet {
			fmt.Printf("> started (pid %d)\n", child.Process.Pid)
		}
	}

	stop := func() {
		if child == nil || child.Process == nil {
			return
		}
		// Kill the whole group; leave no orphans.
		_ = syscall.Kill(-child.Process.Pid, syscall.SIGTERM)
		done := make(chan struct{})
		go func() { _, _ = child.Process.Wait(); close(done) }()
		select {
		case <-done:
		case <-time.After(2 * time.Second):
			_ = syscall.Kill(-child.Process.Pid, syscall.SIGKILL)
		}
		child = nil
	}

	start()

	// Ctrl-C leaves.
	sig := make(chan os.Signal, 1)
	signal.Notify(sig, os.Interrupt, syscall.SIGTERM)
	go func() {
		<-sig
		fmt.Println("\nbye")
		stop()
		os.Exit(0)
	}()

	tick := time.NewTicker(*every)
	defer tick.Stop()

	for range tick.C {
		now := scan(abs)
		if now == last {
			continue
		}
		changed := diff(last, now)
		last = now
		if len(changed) == 0 {
			continue
		}
		if !*quiet {
			fmt.Printf("~ changed: %s\n", strings.Join(changed, ", "))
		}
		stop()
		start()
	}
}

// scan folds path + mtime + size of every relevant file into one fingerprint.
// Same fingerprint means nothing moved, so there is no point restarting.
func scan(root string) string {
	h := sha1.New()
	_ = filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return nil
		}
		if d.IsDir() {
			if skipDir[d.Name()] {
				return filepath.SkipDir
			}
			return nil
		}
		if !watchExt[strings.ToLower(filepath.Ext(path))] {
			return nil
		}
		info, err := d.Info()
		if err != nil {
			return nil
		}
		fmt.Fprintf(h, "%s|%d|%d\n", path, info.ModTime().UnixNano(), info.Size())
		return nil
	})
	return hex.EncodeToString(h.Sum(nil))
}

// diff exists only to print one readable line: which file changed.
func diff(before, after string) []string {
	if before == after {
		return nil
	}
	return []string{"(files changed)"}
}

func fail(format string, a ...any) {
	fmt.Printf("x "+format+"\n", a...)
	os.Exit(1)
}
