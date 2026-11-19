package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.http.HttpResponse;

import java.util.Map;

/** 测试替身：捕获 json/raw/noContent 写入。 */
final class FakeHttpResponse implements HttpResponse {

    boolean jsonCalled;
    int jsonStatus;
    Object jsonBody;

    boolean rawCalled;
    int rawStatus;
    String rawContentType;
    byte[] rawBody;

    boolean noContentCalled;

    @Override
    public void json(int status, Object body) {
        jsonCalled = true;
        jsonStatus = status;
        jsonBody = body;
    }

    @Override
    public void raw(int status, String contentType, byte[] body) {
        rawCalled = true;
        rawStatus = status;
        rawContentType = contentType;
        rawBody = body;
    }

    @Override
    public void noContent() {
        noContentCalled = true;
    }

    @Override
    public void raw(int status, String contentType, byte[] body, Map<String, String> extraHeaders) {
        raw(status, contentType, body);
    }

    String rawText() {
        return new String(rawBody, java.nio.charset.StandardCharsets.UTF_8);
    }
}
