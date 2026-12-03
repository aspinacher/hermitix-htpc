# 交接文档：Q2 注册授权服务端 guard（auth-plugin）

日期：2026-12-03｜批次：Q2-a（服务端半边）｜状态：已收官（Maven 19 模块全绿，红链三探针先红后绿）

## 1. 任务目标

落地 00 §B.1「Q2 终裁=必须由 dad 授权，他人不可自建」的服务端半边：`POST /api/auth/register` 从「公开自注册（仅 registration-open 开关）」改为**授权双态**——users 空表=冷启动引导（首用户匿名创建得 admin）；表非空必须持 `auth:user:manage` 的已认证 Principal 授权。客户端注册分支（Q2-b）不在本批。

## 2. 完成范围

- `plugins/auth/AuthServiceImpl.java`：
  - 新增 `isFirstUser()`（users 空表判定）；register 内授权块置于格式校验之后、重名检查之前（未授权调用不得枚举用户名）；
  - 新增 `softGuard()` 中间件：无 Authorization 头=匿名放行（引导豁免由 register 内 isFirstUser 收口）；带头必须有效 Bearer（方案错/令牌无效=401）——禁「带头静默回落匿名」歧义态；
  - register javadoc 补 Q2 授权口径。
- `plugins/auth/AuthEndpoints.java`：register 路由挂 softGuard；公开路由注释同步（register 从「公开」清单移出）。
- `plugins/auth/AuthPluginConfig.java`：**删除 registration-open**（record 字段/加载行/javadoc/陈余 bool 助手）——Q2 后自注册开关无存在面（不兼容旧代码纪律）；存量配置键被 lookup 自然忽略。
- `application.yml`：删除 `registration-open: true` 行 + 注释改 Q2 授权双态说明。
- 测试：`AuthTestSupport` 删两处 registration-open 夹具 + 新增 `registerAuthorized`（ScopedValue 绑定模拟 guard，JDK25 用 `Carrier.call(Callable)`，ApiException 原样透传）；`AuthLifecycleTest` 重写三个用例（第二个用户走授权/重名断言走授权/「注册关闭」用例换成 Q2 授权矩阵三态+用户名枚举序位断言）；`SessionsManagementTest`、`UserAdminTest` 第二用户改授权注册；`GuardMiddlewareTest` 补 softGuard 三态（无头放行/带头无效 401/非 Bearer 方案 401/有效绑定）。
- 契约文档：04 §148 register 行错误码 `409/429`→`401/403/409/429`，实证备注改 Q2 授权双态口径（含 softGuard 语义）。

## 3. 关键改动与决策

- **引导豁免必须在服务端收口**：softGuard 匿名放行不等于允许注册——双条件（无 Principal AND users 非空）才拒；放行判定（isFirstUser）与授权判定（Principal 权限）都在 register 内闭环，中间件只做「带头必须有效」。
- **授权早于重名检查**：序位即安全属性——否则未授权调用可用 409 枚举已存在用户名（家庭服务器低危但零成本消除）。
- **registration-open 删除而非保留**：Q2 后「全局自注册开关」与「必须 dad 授权」语义冲突，保留=兼容层残留；未知键被 ConfigService lookup 忽略，存量 yml 不破（已同步删 application.yml 行）。
- **softGuard 单独成中间件而非双路由**：路由注册是静态的，无法按运行期 isFirstUser 二选一挂 guard；软中间件是唯一诚实形态。

## 4. 验证方式及结果

- 红链三探针（只改机制、`.tmp/q2_probe.py` 变异/复原、每次复原后复绿）：
  - P1 授权门禁停用（`if (!isFirstUser())`→`if (false)`）→ AuthLifecycleTest 红（匿名注册成功吞掉 assertThrows）；
  - P2 授权块移到重名检查之后 → 枚举序位断言红（`expected: <UNAUTHORIZED> but was: <CONFLICT>`）；
  - P3 softGuard 带头静默放行 → GuardMiddlewareTest 红（无效 Bearer 放行）。
- 全量 Maven（JAVA_HOME=graalvm-ce-25.0.2，19 模块）：**BUILD SUCCESS，640 tests / 0 failures / 0 errors**（auth 插件 36 测，含 Q2 矩阵+softGuard 三态）。
- 文档门禁：check_docs 98 篇 107 卡 PASS 0 违规；audit_trace 107 卡 0 问题（54 端点定义/33 引用不变——本批只改端点行为语义不改端点集合）。

## 5. 已知限制或风险

- 探针脚本曾因 Windows python 不认 MSYS 路径崩在 Maven 调用前，把 P1 变异遗留盘中（.bak 亦被污染）→ 已人工复原并全量复绿；后续红链脚本改由 bash 驱动 Maven（python 只做文件变异），备份先于变异生成。
- `ScopedValue.Carrier` 在 JDK25 是 `call(Callable)` 取值（`run` 只有 Runnable 版）——若 JDK 降版需同步调整测试夹具。
- 服务端「admin 代建成员」的**客户端入口**（账号管理页）未做（session.rs 已注明随账号管理批次）；当前新增成员只能由 dad 侧直接调 API/后续管理 UI。
- 非引导注册的客户端调用（登录页注册分支）尚未接线——Q2-b 完成后登录页可匿名引导注册；在此之前客户端若直调 register 会得到 401 显式反馈（诚实失败，非假功能）。

## 6. 未完成事项

- Q2-b：登录页注册分支（引导态创建管理员表单 → AuthAdapter::register → 入会话槽）+ ui/app 半边。
- Q9：`[parental]` core 配置段（四键+默认策略：总开关默认关/60min/日/周末 10:00-21:00）+ 设置页区块。
- 账号管理批次（admin 代建/改角色/停用的 UI 入口）+ register 上线后的真实联调回归。

## 7. 后续接手所需上下文

- 关键文件：`hermitix-htpc-server/plugins/auth/src/main/java/com/bb_docs/hermitix/auth/{AuthServiceImpl,AuthEndpoints,AuthPluginConfig}.java`；契约锚点=04 §148 register 行；终裁口径=00 §B.1 Q2 行。
- 测试基线：auth 插件 36 测（Q2 矩阵在 AuthLifecycleTest#registerRequiresAdminAfterBootstrap；softGuard 在 GuardMiddlewareTest）；全仓 Maven 640/0。
- 踩坑：Edit 工具在 Windows 会把 LF 文件写成 CRLF（git 侧 autocrlf=true 会再翻）——改 java/md 后跑前先核验换行形态（python count b'\r\n'），归一用二进制 replace；门禁 json 跑完归一回 LF。
- 红链脚本规范形态见 `.tmp/q2_probe.py`（python 变异 + bash 驱动 mvn + 变异前备份 + 复原断言）。