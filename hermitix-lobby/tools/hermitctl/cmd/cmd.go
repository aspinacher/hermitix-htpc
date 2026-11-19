// Package cmd 固化 hermitix-lobby 开发中的重复操作。
package cmd

import (
	"fmt"
)

// Run 执行子命令，返回退出码（0 成功 / 1 执行失败 / 2 用法错误）。
func Run(sub string, args []string) int {
	switch sub {
	case "status":
		return Status()
	case "deploy":
		return Deploy()
	case "client":
		return Client(args)
	case "clean":
		return Clean()
	case "smoke":
		return Smoke(args)
	case "publish":
		return Publish(args)
	case "help", "usage", "-h", "--help":
		Usage()
		return 0
	default:
		fmt.Printf("未知子命令: %s\n\n", sub)
		Usage()
		return 2
	}
}

// Usage 打印帮助。
func Usage() {
	fmt.Print(`hermitctl — hermitix-lobby 开发辅助

用法: hermitctl <子命令> [参数]

  status   Docker 栈/服务端版本/客户端进程/崩溃转储状态一览
  deploy   起 Docker 栈（mysql+server）并等 healthz（8082）
  client   启动 dist 最新版客户端（独立进程；加 --wait 验证存活与 WER）
  clean    清理旧版本产物（按语义版本保留最新 N 版，默认 2；--keep N）
  smoke    跑 e2e-smoke.ps1 全量冒烟（参数透传，如 -Port 8082）
  publish  发布包制品到服务端目录（T-E7-03；-file/-name/-version/-os/-arch/-channel 等）
  help     本帮助

退出码: 0 成功；1 执行失败；2 用法错误
`)
}