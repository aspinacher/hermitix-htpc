package com.bb_docs.hermitix.server.host.http;

import com.bb_docs.hermitix.server.api.http.BodyReads;
import com.bb_docs.hermitix.server.api.http.Envelope;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpResponse;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

/** 响应收集 + 信封统一注入（01 §2.5：data 包装为 {code,message,data,traceId}；Envelope 原样透传）。 */
public final class HttpResponseImpl implements HttpResponse {

    private final String traceId;
    private int status = 200;
    private String contentType = "application/json; charset=utf-8";
    private byte[] body = new byte[0];
    private boolean noContent;
    private boolean oversized;
    private final Map<String, String> headers = new LinkedHashMap<>();

    public HttpResponseImpl(String traceId) {
        this.traceId = traceId;
    }

    @Override
    public void json(int status, Object body) {
        this.status = status;
        if (body instanceof Envelope env) {
            this.body = JsonMapper.write(env);
        } else {
            this.body = JsonMapper.write(Envelope.ok(body, traceId));
        }
    }

    public void error(Envelope envelope, int status) {
        this.status = status;
        this.body = JsonMapper.write(envelope);
    }

    @Override
    public void raw(int status, String contentType, byte[] body) {
        if (rejectOversized(body)) {
            return;
        }
        this.status = status;
        this.contentType = contentType;
        this.body = body;
    }

    @Override
    public void raw(int status, String contentType, byte[] body, Map<String, String> extraHeaders) {
        raw(status, contentType, body);
        // 超限已被改判 413 信封：原请求的 Content-Length/Content-Range 等头与信封不对账，丢弃
        if (!oversized && extraHeaders != null) {
            headers.putAll(extraHeaders);
        }
    }

    /**
     * 纵深防御（07 §3.4 P1-4）：raw 出口复核长度，超 {@link BodyReads#MAX_RAW_BYTES}
     * 改出 413 信封。源头有界读（BodyReads）之外的兜底层——拦未来一切不经 BodyReads 的
     * raw 大户，把「堆穿后 OOM」换成「信封化的 413」。
     */
    private boolean rejectOversized(byte[] body) {
        if (body == null || (long) body.length <= BodyReads.MAX_RAW_BYTES) {
            return false;
        }
        this.status = ErrorCode.PAYLOAD_TOO_LARGE.status();
        this.contentType = "application/json; charset=utf-8";
        this.body = JsonMapper.write(Envelope.error(ErrorCode.PAYLOAD_TOO_LARGE,
                "响应体超过大小上限（" + BodyReads.MAX_RAW_BYTES + " 字节）", traceId));
        this.oversized = true;
        return true;
    }

    @Override
    public void noContent() {
        this.status = 204;
        this.noContent = true;
    }

    public int status() {
        return status;
    }

    public String contentType() {
        return contentType;
    }

    public byte[] body() {
        return body;
    }

    public boolean isNoContent() {
        return noContent;
    }

    public Map<String, String> headers() {
        return headers;
    }

    public String bodyText() {
        return new String(body, StandardCharsets.UTF_8);
    }
}
