package com.bb_docs.hermitix.server.api.http;

/** 平台错误码 → HTTP 状态映射（信封 code 字段的机器可读部分）。 */
public enum ErrorCode {
    BAD_REQUEST(400),
    UNAUTHORIZED(401),
    FORBIDDEN(403),
    NOT_FOUND(404),
    METHOD_NOT_ALLOWED(405),
    CONFLICT(409),
    GONE(410),
    RANGE_NOT_SATISFIABLE(416),
    VALIDATION(422),
    PAYLOAD_TOO_LARGE(413),
    RATE_LIMITED(429),
    /** 第238轮·§3 空间密码：资源已锁定（未解锁的空间），HTTP 423（RFC 4918 WebDAV Locked）。 */
    LOCKED(423),
    EXTERNAL(502),
    INTERNAL(500);

    private final int status;

    ErrorCode(int status) {
        this.status = status;
    }

    public int status() {
        return status;
    }
}
