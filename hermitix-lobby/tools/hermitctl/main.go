// hermitctl — hermitix-lobby 开发辅助命令（固化重复操作：起栈/起客户端/清产物/查状态/跑冒烟）。
package main

import (
	"os"

	"hermitctl/cmd"
)

func main() {
	if len(os.Args) < 2 {
		cmd.Usage()
		os.Exit(2)
	}
	sub, rest := os.Args[1], os.Args[2:]
	code := cmd.Run(sub, rest)
	os.Exit(code)
}