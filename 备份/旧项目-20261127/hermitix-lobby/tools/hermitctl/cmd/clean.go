package cmd

import (
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
)

// Clean 清理旧版本产物：dist/hermitix-lobby-*.zip 与同名目录按语义版本分组，
// 保留最新 keep 版（默认 2），其余整体删除。字典序会误判 0.1.9 > 0.1.13，故必须语义比较。
func Clean() int {
	keep := 2
	for i, a := range os.Args {
		if a == "--keep" && i+1 < len(os.Args) {
			if n, err := strconv.Atoi(os.Args[i+1]); err == nil && n >= 1 && n <= 50 {
				keep = n
			}
		}
	}
	entries, err := os.ReadDir(distDir())
	if err != nil {
		fmt.Println("[clean] 读 dist 失败：", err, "（dist 不存在则先跑 scripts/release.ps1）")
		return 1
	}
	type item struct{ name, ver string }
	var items []item
	for _, e := range entries {
		name := e.Name()
		if !strings.HasPrefix(name, "hermitix-lobby-") {
			continue
		}
		isDir := e.IsDir()
		if !isDir && !strings.HasSuffix(name, ".zip") {
			continue
		}
		ver := strings.TrimSuffix(strings.TrimPrefix(name, "hermitix-lobby-"), ".zip")
		items = append(items, item{name, ver})
	}
	if len(items) == 0 {
		fmt.Println("[clean] dist 无 hermitix-lobby-* 产物，无需清理")
		return 0
	}
	seen := map[string]bool{}
	var vers []string
	for _, it := range items {
		if !seen[it.ver] {
			seen[it.ver] = true
			vers = append(vers, it.ver)
		}
	}
	sort.Slice(vers, func(i, j int) bool { return versionLess(vers[j], vers[i]) })
	if len(vers) <= keep {
		fmt.Printf("[clean] 共 %d 个版本，≤ 保留阈值 %d，无需清理\n", len(vers), keep)
		return 0
	}
	keepSet := map[string]bool{}
	for _, v := range vers[:keep] {
		keepSet[v] = true
	}
	removed := 0
	for _, it := range items {
		if keepSet[it.ver] {
			continue
		}
		full := filepath.Join(distDir(), it.name)
		if err := os.RemoveAll(full); err != nil {
			fmt.Println("[clean] 删除失败：", it.name, err)
			continue
		}
		fmt.Println("[clean] 已删 ", it.name)
		removed++
	}
	fmt.Printf("[clean] 完成：删 %d 项，保留版本 %s\n", removed, strings.Join(vers[:keep], ", "))
	return 0
}
