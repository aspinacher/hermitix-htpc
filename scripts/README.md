# scripts 目录

可重复执行的验证/维护脚本；一次性脚本请放 .tmp/。

## i18n-dict-append.js / i18n-coverage.js（第245轮新增）

| 脚本 | 用途 | 用法 |
|---|---|---|
| `i18n-dict-append.js` | 往 `web/i18n.js` 的 en 词典安全追加翻译：自动给原最后一条补逗号 + `node --check` + 跑覆盖率核对。**存在的意义**：243/244 轮连续三次因「新条目插在无逗号的最后一条之后」导致 i18n.js 整体语法错（I18N 未定义 → 全站中文 + 裸 key）。 | `node scripts/i18n-dict-append.js < .tmp/entries.json`（stdin 传 JSON） |
| `i18n-coverage.js` | 核对 en 词典是否覆盖全部 `T()`（控制台 app.js + 播放器 inline JS）与 `data-i18n`（控制台/播放器 HTML）。缺失即退出码 3 并打印 MISSING。 | `node scripts/i18n-coverage.js` |

覆盖范围（第245轮）：控制台 JS 299 + 控制台 HTML 252 + 播放器 HTML 20 + 播放器 JS 60 = **631 key**；en 词典 678 条。
