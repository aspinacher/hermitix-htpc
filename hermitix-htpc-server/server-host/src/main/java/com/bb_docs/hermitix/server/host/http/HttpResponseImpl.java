package com.bb_docs.hermitix.server.host.http;

import com.bb_docs.hermitix.server.api.http.Envelope;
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
        this.status = status;
        this.contentType = contentType;
        this.body = body;
    }

    @Override
    public void raw(int status, String contentType, byte[] body, Map<String, String> extraHeaders) {
        raw(status, contentType, body);
        headers.putAll(extraHeaders);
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
