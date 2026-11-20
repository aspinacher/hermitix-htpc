# 新域插件脚手架模板（T-16）

从 music/vision/book/learn/docs 五域实践中提炼的最小可运行骨架。复制本目录为 `plugins/<域>-plugin`，按下方改名清单替换占位符即可接入宿主。

## 改名清单（复制后必做）

| 占位符 | 替换为 | 出现文件 |
|---|---|---|
| `<域>plugin` | `<域>-plugin`（如 novel-plugin） | 目录名 / plugin.properties / pom.xml artifactId / manifest Plugin-Id |
| `<域>` | 域名（如 novel） | 包路径 com/bb_docs/hermitix/<域>/ 全部文件 |
| `XxPlugin` | `<域首字母大写>Plugin` | Plugin-Class / 主类文件名 |
| `/api/<域>` | 路由前缀 | Endpoints 注册 |
| `flyway_schema_history_<域>plugin` | 独立 history 表名 | 主类 MIGRATION_HISTORY |
| `<域>:read`/`<域>:write` | 权限点（如需） | Guard 挂载路由 |

## 接入步骤（docs/05 §4 标准动作）

1. 根 pom.xml `<modules>` 加 `plugins/<域>-plugin`。
2. application.yml 加 `plugins.<域>-plugin:` 配置段（s3 段按需）。
3. 写 V1 迁移（MySQL8/H2 双兼容：无 ENGINE 子句、VARCHAR(36) 主键）。
4. 单测：复制任一域的 H2DataAccess 夹具（MODE=MySQL 必带）。
5. `mvn -pl plugins/<域>-plugin -am test` 全绿。
6. 构建部署：package → assemble dist → compose build/up → /health 看 STARTED。
7. 真跑验收 → 控制台加入口页 → 提交推送。

## 硬约束（五域踩坑沉淀）

- 插件第三方依赖必须同时加进 **server-host/pom.xml**（入宿主 fat jar，父加载器统一加载）；否则 handler 抛 NoClassDefFoundError（Error，catch Exception 接不住）→ Empty reply。
- H2 测试夹具 URL 必须带 `MODE=MySQL`。
- dist/plugins 目录名必须 = Plugin-Id；构建后必须拷新 app.jar 到 dist。
- MyBatis XML resultType 与接口返回类型严格一致（long/int 拆箱坑）。
