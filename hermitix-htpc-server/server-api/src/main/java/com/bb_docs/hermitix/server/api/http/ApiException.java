package com.bb_docs.hermitix.server.api.http;

/** 业务异常：宿主统一转 {code,message,data,traceId} 错误信封。 */
public class ApiException extends RuntimeException {

    private final ErrorCode code;

    public ApiException(ErrorCode code, String message) {
        super(message);
        this.code = code;
    }

    public ApiException(ErrorCode code, String message, Throwable cause) {
        super(message, cause);
        this.code = code;
    }

    public ErrorCode code() {
        return code;
    }

    public int httpStatus() {
        return code.status();
    }

    public static ApiException badRequest(String msg) {
        return new ApiException(ErrorCode.BAD_REQUEST, msg);
    }

    public static ApiException unauthorized(String msg) {
        return new ApiException(ErrorCode.UNAUTHORIZED, msg);
    }

    public static ApiException forbidden(String msg) {
        return new ApiException(ErrorCode.FORBIDDEN, msg);
    }

    public static ApiException notFound(String msg) {
        return new ApiException(ErrorCode.NOT_FOUND, msg);
    }

    public static ApiException conflict(String msg) {
        return new ApiException(ErrorCode.CONFLICT, msg);
    }

    public static ApiException validation(String msg) {
        return new ApiException(ErrorCode.VALIDATION, msg);
    }

    public static ApiException internal(String msg) {
        return new ApiException(ErrorCode.INTERNAL, msg);
    }
}
