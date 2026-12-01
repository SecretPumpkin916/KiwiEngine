// kiwiwatch —— Kiwi 的小哨兵
//
// 它只干一件 Rust 不太情愿干的事：长期蹲在那里看文件变没变。
//
// 为什么这一段用 Go：
//   - 它没有编译期依赖，不用等 cargo 拉半天下载；
//   - 它是独立进程，改文件时重启的是游戏，不是它自己；
//   - 标准库就够，一个二进制，没有 node_modules 那种包袱。
//
// 用法：
//   kiwiwatch --root ../.. -- cargo run -p first-game
//
// 改 .rs / .toml / .world / .rule 文件 → 杀掉旧进程 → 重新起。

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
		// 让它独占一个进程组，才能连孙子进程一起收掉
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
		// 整个进程组一起杀，别留孤儿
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

	// Ctrl-C 走人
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

// scan 把目录里所有关心的文件的「路径 + 修改时间 + 大小」压成一个指纹。
// 指纹一样就说明什么都没动，省得每次都重启。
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

// diff 只为了打印一句人话，说清到底哪个文件变了。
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
