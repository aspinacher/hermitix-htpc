package com.bb_docs.hermitix.server.api.http;

/**
 * 读取/响应体超过尺寸上限（07-内存治理方案 §3.4 P1-4）。
 *
 * <p>宿主对 {@link ApiException} 统一转 {code,message,data,traceId} 信封并按
 * {@link ErrorCode#status()} 落 HTTP 状态（本异常=413）。注意它是 RuntimeException：
 * 宽泛 {@code catch (Exception)} 的读点若不重抛会被吞成别的错误码，调用方须显式
 * 重排（见 VisionEndpoints.originalPhoto）。
 */
public final class PayloadTooLargeException extends ApiException {

    public PayloadTooLargeException(String message) {
        super(ErrorCode.PAYLOAD_TOO_LARGE, message);
    }
}