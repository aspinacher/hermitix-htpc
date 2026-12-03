package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.auth.mapper.AuthPairMapper;
import com.bb_docs.hermitix.auth.mapper.RememberTokenMapper;
import com.bb_docs.hermitix.auth.mapper.RevokedTokenMapper;
import com.bb_docs.hermitix.auth.mapper.SessionMapper;
import com.bb_docs.hermitix.auth.mapper.UserCredentialMapper;
import com.bb_docs.hermitix.auth.mapper.UserMapper;
import com.bb_docs.hermitix.auth.mapper.UserPermissionMapper;
import com.bb_docs.hermitix.auth.mapper.UserRoleMapper;
import com.bb_docs.hermitix.auth.model.CredentialRow;
import com.bb_docs.hermitix.auth.model.PairRow;
import com.bb_docs.hermitix.auth.model.RememberRow;
import com.bb_docs.hermitix.auth.model.SessionRow;
import com.bb_docs.hermitix.auth.model.UserRow;
import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.CacheService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import io.jsonwebtoken.Claims;

import java.time.Instant;
import java.time.temporal.ChronoUnit;
import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.UUID;

/**
 * AuthService 实现（FP-C11~C15，docs/03 CP-1 + docs/01 §10）：
 * access=JWT HS256、refresh=随机 UUID sha256 入库 + 单次轮换、revoked_tokens 撤销表（修 S1 两个吊销缺陷）。
 * 跨插件类型全部走 server-api（Principal / AuthService / DataAccess SPI）。
 * 说明：DataAccess SPI 的 mapper() 为「单次调用一会话」，本实现将写序列化为单语句/CAS 语句
 * （rotateRefresh/markBound 均带版本谓词），组合写以补偿回退保证一致（SPI 暂无会话透传，P2 评估）。
 */
public final class AuthServiceImpl implements AuthService {

    /** guard 绑定的当前主体（ScopedValue，JEP 506；handler 同步栈内有效，与 data-plugin SqlTemplate 同范式）。 */
    static final ScopedValue<Principal> CURRENT = ScopedValue.newInstance();

    private final DataAccess data;
    private final JwtService jwt;
    private final AuthPluginConfig config;
    private final EventBus events; // 可为 null（测试/无事件插件场景）
    /** 缓存（CP-4：吊销快检）；可为 null（cache-plugin 未就绪/降级时纯 DB 路径，行为不变）。 */
    private final CacheService cache;
    private final RateLimiter pairLimiter = new RateLimiter();
    private final RateLimiter loginLimiter = new RateLimiter();
    private final RateLimiter registerLimiter = new RateLimiter();

    public AuthServiceImpl(DataAccess data, AuthPluginConfig config, EventBus events) {
        this(data, config, events, null);
    }

    public AuthServiceImpl(DataAccess data, AuthPluginConfig config, EventBus events, CacheService cache) {
        this.data = data;
        this.jwt = new JwtService(config.jwtSecret(), config.accessTtlMinutes());
        this.config = config;
        this.events = events;
        this.cache = cache;
    }

    // ---------------------------------------------------------------- AuthService SPI

    /** 吊销快检（CP-4）：Redis 命中即拒；未命中/不可用回落 DB——两种状态下行为一致（硬性验收点）。 */
    private boolean isRevoked(String jti) {
        if (cache != null && cache.available()) {
            Boolean hit = cache.get("auth:revoked:" + jti, Boolean.class);
            if (Boolean.TRUE.equals(hit)) {
                return true;
            }
        }
        return data.mapper(RevokedTokenMapper.class).existsByJti(jti);
    }

    /** 登记吊销：写 DB（权威）+ 尽力写 Redis 快检键（TTL≈剩余有效期，失败仅忽略）。 */
    private void markRevoked(String jti, long userId, Instant expiresAt) {
        data.mapper(RevokedTokenMapper.class).insertRevoked(jti, userId, expiresAt);
        if (cache != null && cache.available() && expiresAt != null && expiresAt.isAfter(Instant.now())) {
            cache.set("auth:revoked:" + jti, Boolean.TRUE,
                    java.time.Duration.between(Instant.now(), expiresAt).plusSeconds(60));
        }
    }

    @Override
    public Principal authenticate(String token) {
        Claims claims = jwt.parse(token);
        String jti = str(claims.get("jti"));
        String sessionId = str(claims.get("sid"));
        String userId = claims.getSubject();
        if (jti == null || sessionId == null) {
            throw ApiException.unauthorized("access token 缺少 jti/sid 声明");
        }
        if (isRevoked(jti)) {
            throw ApiException.unauthorized("access token 已吊销");
        }
        SessionRow session = data.mapper(SessionMapper.class).selectById(sessionId);
        if (session == null || session.revokedAt() != null) {
            throw ApiException.unauthorized("会话不存在或已吊销");
        }
        if (session.expiresAt().isBefore(Instant.now())) {
            throw ApiException.unauthorized("会话已过期");
        }
        if (!userId.equals(String.valueOf(session.userId()))) {
            throw ApiException.unauthorized("token 与会话归属不一致");
        }
        UserRow user = data.mapper(UserMapper.class).selectById(session.userId());
        if (user == null) {
            throw ApiException.unauthorized("用户不存在");
        }
        if (!"enabled".equalsIgnoreCase(user.getStatus())) {
            throw ApiException.unauthorized("账号已禁用");
        }
        List<String> roles = data.mapper(UserRoleMapper.class).selectRoleNamesByUserId(user.getId());
        Set<String> permissions = new LinkedHashSet<>(
                data.mapper(UserPermissionMapper.class).selectPermissionNamesByUserId(user.getId()));
        String device = str(claims.get("device"));
        return new Principal(String.valueOf(user.getId()), user.getUsername(), Set.copyOf(roles),
                permissions, device == null ? "unknown" : device);
    }

    @Override
    public void requirePermission(String permission) {
        Principal principal = current();
        if (principal == null) {
            throw ApiException.unauthorized("当前请求未认证（无 Principal）");
        }
        if (!principal.hasPermission(permission)) {
            throw ApiException.forbidden("缺少权限: " + permission);
        }
    }

    @Override
    public Principal current() {
        return CURRENT.isBound() ? CURRENT.get() : null;
    }

    @Override
    public Middleware guard() {
        return (exchange, chain) -> {
            String header = exchange.request().header("Authorization");
            if (header == null || header.isBlank()) {
                throw ApiException.unauthorized("缺少 Authorization 头");
            }
            String prefix = "Bearer ";
            if (!header.startsWith(prefix)) {
                throw ApiException.unauthorized("Authorization 头须为 Bearer 方案");
            }
            String token = header.substring(prefix.length()).trim();
            Principal principal = authenticate(token);
            ScopedValue.where(CURRENT, principal).run(() -> {
                try {
                    chain.proceed(exchange);
                } catch (RuntimeException failure) {
                    throw failure;
                } catch (Exception failure) {
                    throw new IllegalStateException("auth-plugin: 中间件链推进失败", failure);
                }
            });
        };
    }

    // ---------------------------------------------------------------- 业务（endpoint 调）

    /**
     * 冷启动引导态判定：users 空表=尚无任何账号——此时 register 允许匿名自注册
     * （首用户得 admin，Q2「dad 授权」的出生点）；表非空后一律需管理员授权。
     */
    public boolean isFirstUser() {
        return data.mapper(UserMapper.class).countUsers() == 0;
    }

    /**
     * 软鉴权中间件（Q2 register 专用）：Authorization 头缺席=匿名放行（冷启动引导
     * 注册由 register 内 isFirstUser 判定收口）；头存在则必须解析出有效 Principal
     * （Bearer 方案缺失/令牌无效=401）——禁「带了头却静默回落匿名」的歧义态，
     * 否则调用方无法区分「未授权」与「引导豁免」。
     */
    public Middleware softGuard() {
        return (exchange, chain) -> {
            String header = exchange.request().header("Authorization");
            if (header == null || header.isBlank()) {
                chain.proceed(exchange);
                return;
            }
            String prefix = "Bearer ";
            if (!header.startsWith(prefix)) {
                throw ApiException.unauthorized("Authorization 头须为 Bearer 方案");
            }
            Principal principal = authenticate(header.substring(prefix.length()).trim());
            ScopedValue.where(CURRENT, principal).run(() -> {
                try {
                    chain.proceed(exchange);
                } catch (RuntimeException failure) {
                    throw failure;
                } catch (Exception failure) {
                    throw new IllegalStateException("auth-plugin: 中间件链推进失败", failure);
                }
            });
        };
    }

    /**
     * 首用户注册得 admin（users 空表时，保留 lobby 现行为），其后默认 user。
     *
     * Q2 授权（00 §B.1「必须由 dad 授权，他人不可自建」）：users 空表=冷启动引导——
     * 首用户匿名自注册（dad 持管理员账号登场）；此后必须由持 {@code auth:user:manage}
     * 的已认证 Principal 授权（guard/softGuard 绑定 CURRENT）。授权判定置于重名检查
     * 之前：未授权调用不得借此探测用户名存在性。
     */
    public UserView register(String username, String password, String email, String clientIp) {
        if (!registerLimiter.tryAcquire(clientIp == null || clientIp.isBlank() ? "unknown" : clientIp,
                config.registerRateLimitPerMinute())) {
            throw new ApiException(ErrorCode.RATE_LIMITED,
                    "注册过于频繁（同 IP 每分钟 " + config.registerRateLimitPerMinute() + " 次）");
        }
        String normalized = username == null ? "" : username.trim().toLowerCase(Locale.ROOT);
        if (!normalized.matches("[a-z0-9_-]{2,64}")) {
            throw ApiException.validation("用户名须为 2-64 位小写字母/数字/下划线/连字符");
        }
        if (password == null || password.length() < 6 || password.length() > 128) {
            throw ApiException.validation("密码长度须为 6-128");
        }
        if (email != null && !email.isBlank() && email.length() > 255) {
            throw ApiException.validation("email 长度须 <= 255");
        }
        if (!isFirstUser()) {
            Principal principal = current();
            if (principal == null) {
                throw ApiException.unauthorized("注册需管理员授权（请携带管理员 Bearer；系统首次部署可匿名创建管理员）");
            }
            if (!principal.hasPermission("auth:user:manage")) {
                throw ApiException.forbidden("注册需管理员权限 auth:user:manage");
            }
        }
        if (data.mapper(UserMapper.class).selectByUsername(normalized) != null) {
            throw ApiException.conflict("用户名已存在: " + normalized);
        }
        boolean first = isFirstUser();
        String role = first ? "admin" : "user";
        UserRow user = new UserRow();
        user.setUsername(normalized);
        user.setEmail(email == null || email.isBlank() ? null : email.trim());
        user.setDisplayName(normalized);
        user.setStatus("enabled");
        data.mapper(UserMapper.class).insertUser(user);
        try {
            data.mapper(UserCredentialMapper.class)
                    .insertCredential(user.getId(), PasswordHasher.currentAlgo(), PasswordHasher.hash(password));
            data.mapper(UserRoleMapper.class).addRole(user.getId(), role);
        } catch (RuntimeException failure) {
            // 补偿：删用户（级联删 credential/user_roles），避免半截账号
            try {
                data.mapper(UserMapper.class).deleteById(user.getId());
            } catch (RuntimeException ignored) {
                // 补偿失败交给运维巡检，原异常优先
            }
            throw failure;
        }
        return new UserView(user.getId(), normalized, user.getEmail(), "enabled", List.of(role));
    }

    /** 账密登录；BCrypt 存量验证通过即升级 Argon2id（04 §3 合并迁移策略）。 */
    public AuthTokens login(String username, String password, String device) {
        return login(username, password, device, false, null);
    }

    /** 账敏登录；remember=true 时签发 selector:validator（FP-C13）。 */
    public AuthTokens login(String username, String password, String device, boolean remember, String clientIp) {
        if (!loginLimiter.tryAcquire(clientIp == null || clientIp.isBlank() ? "unknown" : clientIp,
                config.loginRateLimitPerMinute())) {
            throw new ApiException(ErrorCode.RATE_LIMITED,
                    "登录尝试过于频繁（同 IP 每分钟 " + config.loginRateLimitPerMinute() + " 次）");
        }
        String normalized = username == null ? "" : username.trim().toLowerCase(Locale.ROOT);
        UserRow user = data.mapper(UserMapper.class).selectByUsername(normalized);
        if (user == null) {
            throw ApiException.unauthorized("用户名或密码错误");
        }
        if (!"enabled".equalsIgnoreCase(user.getStatus())) {
            throw ApiException.forbidden("账号已禁用");
        }
        CredentialRow credential = data.mapper(UserCredentialMapper.class).selectByUserId(user.getId());
        if (credential == null || !PasswordHasher.verify(password, credential.algo(), credential.passwordHash())) {
            throw ApiException.unauthorized("用户名或密码错误");
        }
        if (PasswordHasher.needsUpgrade(credential.algo())) {
            data.mapper(UserCredentialMapper.class).updateCredential(user.getId(), PasswordHasher.currentAlgo(),
                    PasswordHasher.hash(password));
        }
        List<String> roles = data.mapper(UserRoleMapper.class).selectRoleNamesByUserId(user.getId());
        String deviceId = device == null || device.isBlank() ? "unknown" : device;
        AuthTokens tokens = issueTokens(user.getId(), roles, deviceId);
        return remember ? tokens.withRemember(issueRemember(user.getId())) : tokens;
    }

    public AuthTokens issueTokens(long userId, List<String> roles, String device) {
        String sessionId = UUID.randomUUID().toString();
        String refresh = UUID.randomUUID().toString();
        String accessJti = UUID.randomUUID().toString();
        String refreshJti = UUID.randomUUID().toString();
        Instant expiresAt = Instant.now().plus(config.refreshTtlDays(), ChronoUnit.DAYS);
        data.mapper(SessionMapper.class).insertSession(sessionId, userId, device, accessJti, refreshJti,
                TokenHash.sha256Hex(refresh), expiresAt);
        String access = jwt.issue(String.valueOf(userId), device, roles, accessJti, sessionId);
        publishLogin(userId, device);
        return new AuthTokens(userId, access, refresh, jwt.accessTtlSeconds(), null);
    }

    /** refresh 单次轮换：旧 refresh 即时失效（CAS 谓词保证并发安全）。 */
    public AuthTokens refresh(String refreshToken) {
        if (refreshToken == null || refreshToken.isBlank()) {
            throw ApiException.unauthorized("refresh 令牌为空");
        }
        String oldHash = TokenHash.sha256Hex(refreshToken);
        SessionRow session = data.mapper(SessionMapper.class).selectByRefreshHash(oldHash);
        if (session == null) {
            throw ApiException.unauthorized("refresh 令牌无效");
        }
        if (session.expiresAt().isBefore(Instant.now())) {
            throw ApiException.unauthorized("refresh 令牌已过期");
        }
        String nextRefresh = UUID.randomUUID().toString();
        String nextAccessJti = UUID.randomUUID().toString();
        int rotated = data.mapper(SessionMapper.class).rotateRefresh(session.id(), oldHash,
                nextAccessJti, UUID.randomUUID().toString(),
                TokenHash.sha256Hex(nextRefresh), Instant.now().plus(config.refreshTtlDays(), ChronoUnit.DAYS));
        if (rotated == 0) {
            throw ApiException.unauthorized("refresh 令牌已被使用（单次轮换）");
        }
        UserRow user = data.mapper(UserMapper.class).selectById(session.userId());
        if (user == null || !"enabled".equalsIgnoreCase(user.getStatus())) {
            throw ApiException.unauthorized("用户不存在或已禁用");
        }
        List<String> roles = data.mapper(UserRoleMapper.class).selectRoleNamesByUserId(user.getId());
        String access = jwt.issue(String.valueOf(user.getId()), session.device(), roles,
                nextAccessJti, session.id());
        return new AuthTokens(session.userId(), access, nextRefresh, jwt.accessTtlSeconds(), null);
    }

    /** 登出：吊销当前会话 + 撤销当前 access jti（DB 撤销表）。 */
    public void logout(String accessToken) {
        Claims claims = jwt.parse(accessToken);
        String jti = str(claims.get("jti"));
        String sessionId = str(claims.get("sid"));
        if (sessionId != null) {
            data.mapper(SessionMapper.class).revokeById(sessionId);
        }
        if (jti != null) {
            markRevoked(jti, Long.parseLong(claims.getSubject()),
                    Instant.now().plus(config.refreshTtlDays(), ChronoUnit.DAYS));
        }
    }

    /** 改密：校验旧密码 → 重写 Argon2id → 全会话吊销（refresh + 未过期 access 均失效）。 */
    public void changePassword(String userId, String oldPassword, String newPassword) {
        if (newPassword == null || newPassword.length() < 6 || newPassword.length() > 128) {
            throw ApiException.validation("新密码长度须为 6-128");
        }
        long uid = Long.parseLong(userId);
        CredentialRow credential = data.mapper(UserCredentialMapper.class).selectByUserId(uid);
        if (credential == null || !PasswordHasher.verify(oldPassword, credential.algo(), credential.passwordHash())) {
            throw ApiException.unauthorized("原密码错误");
        }
        data.mapper(UserCredentialMapper.class).updateCredential(uid, PasswordHasher.currentAlgo(),
                PasswordHasher.hash(newPassword));
        revokeAllSessions(uid);
    }

    /** 管理员重置密码：直接重写散列 + 全会话吊销。 */
    public void resetPassword(String userId, String newPassword) {
        if (newPassword == null || newPassword.length() < 6 || newPassword.length() > 128) {
            throw ApiException.validation("新密码长度须为 6-128");
        }
        long uid = Long.parseLong(userId);
        if (data.mapper(UserMapper.class).selectById(uid) == null) {
            throw ApiException.notFound("用户不存在: " + userId);
        }
        data.mapper(UserCredentialMapper.class).updateCredential(uid, PasswordHasher.currentAlgo(),
                PasswordHasher.hash(newPassword));
        revokeAllSessions(uid);
    }

    /** 账号禁用/启用（FP-C16；禁用时全会话吊销）。 */
    public void setDisabled(String userId, boolean disabled) {
        long uid = Long.parseLong(userId);
        if (data.mapper(UserMapper.class).selectById(uid) == null) {
            throw ApiException.notFound("用户不存在: " + userId);
        }
        data.mapper(UserMapper.class).updateStatus(uid, disabled ? "disabled" : "enabled");
        revokeAllSessions(uid);
    }

    /** 设置用户角色（FP-C15，单角色模型：先清后授）。 */
    public void setRole(String userId, String role) {
        long uid = Long.parseLong(userId);
        if (data.mapper(UserMapper.class).selectById(uid) == null) {
            throw ApiException.notFound("用户不存在: " + userId);
        }
        if (!data.mapper(UserRoleMapper.class).existsRole(role)) {
            throw ApiException.validation("角色不存在: " + role);
        }
        data.mapper(UserRoleMapper.class).deleteAllRoles(uid);
        data.mapper(UserRoleMapper.class).addRole(uid, role);
    }

    // ---- server-api AuthService SPI 用户管理三方法（lobby 的 /api/admin/users/* 契约委托；内部实现复用同名私有逻辑）----

    @Override
    public void setUserRole(String userId, String role) {
        setRole(userId, role);
    }

    @Override
    public void setUserDisabled(String userId, boolean disabled) {
        setDisabled(userId, disabled);
    }

    @Override
    public void resetUserPassword(String userId, String newPassword) {
        resetPassword(userId, newPassword);
    }

    public UserView profile(String userId) {
        long uid = Long.parseLong(userId);
        UserRow user = data.mapper(UserMapper.class).selectById(uid);
        if (user == null) {
            throw ApiException.notFound("用户不存在: " + userId);
        }
        List<String> roles = data.mapper(UserRoleMapper.class).selectRoleNamesByUserId(uid);
        return new UserView(user.getId(), user.getUsername(), user.getEmail(), user.getStatus(), roles);
    }

    public List<SessionView> sessions(String userId) {
        List<SessionView> out = new ArrayList<>();
        for (SessionRow row : data.mapper(SessionMapper.class).selectByUserId(Long.parseLong(userId))) {
            out.add(new SessionView(row.id(), row.device(), row.createdAt(), row.expiresAt(), row.revokedAt() == null));
        }
        return out;
    }

    /** 吊销自己的指定会话；不存在/非本人返回 false（handler 转 404）。 */
    public boolean revokeSession(String userId, String sessionId) {
        long uid = Long.parseLong(userId);
        SessionRow row = data.mapper(SessionMapper.class).selectById(sessionId);
        if (row == null || row.userId() != uid || row.revokedAt() != null) {
            return false;
        }
        data.mapper(SessionMapper.class).revokeByIdAndUser(sessionId, uid);
        if (row.accessJti() != null) {
            markRevoked(row.accessJti(), uid, refreshHorizon());
        }
        return true;
    }

    // ---------------------------------------------------------------- FP-C12 扫码配对

    /** 创建配对（同 IP 限速；二维码数据 hermitix://pair/{id}/expires_in={ttl}）。 */
    public PairCreated createPair(String clientIp) {
        if (!pairLimiter.tryAcquire(clientIp == null || clientIp.isBlank() ? "unknown" : clientIp,
                config.pairRateLimitPerMinute())) {
            throw new ApiException(ErrorCode.RATE_LIMITED,
                    "配对创建过于频繁（同 IP 每分钟 " + config.pairRateLimitPerMinute() + " 次）");
        }
        String pairId = UUID.randomUUID().toString();
        Instant expiresAt = Instant.now().plus(config.pairTtlSeconds(), ChronoUnit.SECONDS);
        data.mapper(AuthPairMapper.class).insertPair(pairId, expiresAt);
        String qr = "hermitix://pair/" + pairId + "/expires_in=" + config.pairTtlSeconds();
        return new PairCreated(pairId, qr, config.pairTtlSeconds(), expiresAt);
    }

    /** 轮询配对状态：pending / bound（含 token）/ 已过期（410）。 */
    public PairStatus pollPair(String pairId) {
        PairRow row = data.mapper(AuthPairMapper.class).selectById(pairId);
        if (row == null) {
            throw ApiException.notFound("配对不存在: " + pairId);
        }
        if ("pending".equals(row.status()) && row.expiresAt().isBefore(Instant.now())) {
            data.mapper(AuthPairMapper.class).markExpired(pairId);
            throw new ApiException(ErrorCode.GONE, "配对已过期");
        }
        if ("bound".equals(row.status())) {
            return new PairStatus("bound", row.accessToken(), row.refreshToken(), jwt.accessTtlSeconds());
        }
        if ("expired".equals(row.status())) {
            throw new ApiException(ErrorCode.GONE, "配对已过期");
        }
        return new PairStatus("pending", null, null, null);
    }

    /** 手机端绑定（需已认证）：发 access+refresh 并落 pair 行，重复绑定冲突。 */
    public AuthTokens bindPair(String pairId, String userId) {
        PairRow row = data.mapper(AuthPairMapper.class).selectById(pairId);
        if (row == null) {
            throw ApiException.notFound("配对不存在: " + pairId);
        }
        if (row.expiresAt().isBefore(Instant.now())) {
            data.mapper(AuthPairMapper.class).markExpired(pairId);
            throw new ApiException(ErrorCode.GONE, "配对已过期");
        }
        int bound = data.mapper(AuthPairMapper.class).markBound(pairId, Long.parseLong(userId));
        if (bound == 0) {
            throw ApiException.conflict("配对已被处理（已绑定或已过期）");
        }
        List<String> roles = data.mapper(UserRoleMapper.class).selectRoleNamesByUserId(Long.parseLong(userId));
        AuthTokens tokens = issueTokens(Long.parseLong(userId), roles, "pair");
        data.mapper(AuthPairMapper.class).storeTokens(pairId, tokens.access(), tokens.refresh());
        return tokens;
    }

    // ---------------------------------------------------------------- FP-C13 Remember Me

    /** 登录时勾选：签发 selector:validator（30 天滑动）。 */
    public String issueRemember(long userId) {
        String selector = UUID.randomUUID().toString().replace("-", "");
        String validator = PasswordHasher.randomToken();
        data.mapper(RememberTokenMapper.class).insertToken(selector, TokenHash.sha256Hex(validator), userId,
                Instant.now().plus(config.rememberDays(), ChronoUnit.DAYS));
        return selector + ":" + validator;
    }

    /** remember_token 自动登录（滑动续期：用后即轮换）。 */
    public AuthTokens autoLogin(String rememberToken) {
        if (rememberToken == null || !rememberToken.contains(":")) {
            throw ApiException.unauthorized("remember 令牌格式非法（selector:validator）");
        }
        int sep = rememberToken.indexOf(':');
        String selector = rememberToken.substring(0, sep);
        String validator = rememberToken.substring(sep + 1);
        RememberRow row = data.mapper(RememberTokenMapper.class).selectBySelector(selector);
        if (row == null || row.expiresAt().isBefore(Instant.now())) {
            throw ApiException.unauthorized("remember 令牌无效或已过期");
        }
        if (!TokenHash.matchesHex(row.validatorHash(), TokenHash.sha256Hex(validator))) {
            throw ApiException.unauthorized("remember 令牌校验失败");
        }
        int consumed = data.mapper(RememberTokenMapper.class).deleteBySelector(selector, row.validatorHash());
        if (consumed == 0) {
            throw ApiException.unauthorized("remember 令牌已被使用（单次轮换）");
        }
        String rotated = issueRemember(row.userId());
        UserRow user = data.mapper(UserMapper.class).selectById(row.userId());
        if (user == null || !"enabled".equalsIgnoreCase(user.getStatus())) {
            throw ApiException.unauthorized("用户不存在或已禁用");
        }
        List<String> roles = data.mapper(UserRoleMapper.class).selectRoleNamesByUserId(row.userId());
        AuthTokens tokens = issueTokens(row.userId(), roles, "remember");
        return tokens.withRemember(rotated);
    }

    // ---------------------------------------------------------------- 内部

    private Instant refreshHorizon() {
        return Instant.now().plus(Math.max(1L, config.refreshTtlDays()), ChronoUnit.DAYS);
    }

    /** 吊销本人的全部会话（DELETE /api/auth/sessions，FP-C14 一键下线所有设备）。 */
    public void revokeAllSessions(String userId) {
        revokeAllSessions(Long.parseLong(userId));
    }

    private void revokeAllSessions(long userId) {
        List<SessionRow> rows = data.mapper(SessionMapper.class).selectByUserId(userId);
        List<String> jtis = new ArrayList<>();
        for (SessionRow row : rows) {
            if (row.revokedAt() == null && row.accessJti() != null) {
                jtis.add(row.accessJti());
            }
        }
        data.mapper(SessionMapper.class).revokeByUserId(userId);
        Instant exp = refreshHorizon();
        for (String jti : jtis) {
            markRevoked(jti, userId, exp);
        }
    }

    private void publishLogin(long userId, String device) {
        if (events == null) {
            return;
        }
        events.publish(new ServerEvent.UserLoggedIn(String.valueOf(userId), device, Instant.now()));
    }

    private static String str(Object value) {
        return value == null ? null : String.valueOf(value);
    }

    /** 测试探针：配对限流当前计数。 */
    long rateCount(String key) {
        return pairLimiter.count(key);
    }

    // ---------------------------------------------------------------- HTTP 层响应 DTO

    public record UserView(long userId, String username, String email, String status, List<String> roles) {
    }

    public record AuthTokens(long userId, String access, String refresh, Long expiresIn, String remember) {

        AuthTokens withRemember(String remember) {
            return new AuthTokens(userId, access, refresh, expiresIn, remember);
        }
    }

    public record SessionView(String id, String device, Instant createdAt, Instant expiresAt, boolean active) {
    }

    public record PairCreated(String pairId, String qrData, int expiresIn, Instant expiresAt) {
    }

    public record PairStatus(String status, String access, String refresh, Long expiresIn) {
    }
}
