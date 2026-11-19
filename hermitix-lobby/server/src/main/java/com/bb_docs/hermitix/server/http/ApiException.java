package com.bb_docs.hermitix.server.http;

/// 与 hermit-core::HermitError 语义对齐的 HTTP 错误。
public class ApiException extends RuntimeException {
    private final int status;
    private final String code;

    public ApiException(int status, String code, String message) {
        super(message);
        this.status = status;
        this.code = code;
    }

    public static ApiException badRequest(String m) { return new ApiException(400, "BAD_REQUEST", m); }
    public static ApiException unauthorized() { return new ApiException(401, "UNAUTHORIZED", "unauthorized"); }
    public static ApiException forbidden() { return new ApiException(403, "FORBIDDEN", "forbidden"); }
    public static ApiException notFound(String m) { return new ApiException(404, "NOT_FOUND", m); }
    public static ApiException conflict(String m) { return new ApiException(409, "CONFLICT", m); }
    public static ApiException validation(String m) { return new ApiException(422, "VALIDATION", m); }
    public static ApiException rateLimited() { return new ApiException(429, "RATE_LIMITED", "rate limited"); }
    public static ApiException external(String m) { return new ApiException(502, "EXTERNAL", m); }
    public static ApiException internal(String m) { return new ApiException(500, "INTERNAL", m); }

    public int getStatus() { return status; }
    public String getCode() { return code; }
}