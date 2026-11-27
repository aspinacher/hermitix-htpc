package com.bb_docs.hermitix.server.http;

import io.netty.buffer.Unpooled;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.SimpleChannelInboundHandler;
import io.netty.handler.codec.http.DefaultFullHttpResponse;
import io.netty.handler.codec.http.FullHttpRequest;
import io.netty.handler.codec.http.FullHttpResponse;
import io.netty.handler.codec.http.HttpHeaderNames;
import io.netty.handler.codec.http.HttpResponseStatus;
import io.netty.handler.codec.http.HttpVersion;
import java.nio.charset.StandardCharsets;

/// 统一请求处理：路由 → 响应（或 404）。
public class HttpHandler extends SimpleChannelInboundHandler<FullHttpRequest> {
    private final Router router;

    public HttpHandler(Router router) {
        this.router = router;
    }

    @Override
    protected void channelRead0(ChannelHandlerContext ctx, FullHttpRequest req) {
        String body = req.content().toString(StandardCharsets.UTF_8);
        Ctx c = new Ctx(req, body);
        try {
            if (!router.handle(c)) {
                write(ctx, 404, Json.write(java.util.Map.of("status", 404, "code", "NOT_FOUND", "message", "no route")));
            } else if (!c.responded) {
                write(ctx, 204, "");
            }
        } catch (Ctx.ResponseSignal sig) {
            write(ctx, sig.status, sig.payload);
        } catch (Ctx.BinarySignal sig) {
            writeBinary(ctx, sig.status, sig.data, sig.contentType, sig.extraHeaders);
        } catch (ApiException e) {
            System.err.println("[api] " + c.method + " " + c.path + " -> " + e.getStatus() + " " + e.getCode() + ": " + e.getMessage());
            write(ctx, e.getStatus(), Json.write(java.util.Map.of("status", e.getStatus(), "code", e.getCode(), "message", String.valueOf(e.getMessage()))));
        } catch (IllegalArgumentException e) {
            write(ctx, 422, Json.write(java.util.Map.of("status", 422, "code", "VALIDATION", "message", String.valueOf(e.getMessage()))));
        } catch (Exception e) {
            System.err.println("[http] unhandled: " + e);
            e.printStackTrace();
            write(ctx, 500, Json.write(java.util.Map.of("status", 500, "code", "INTERNAL", "message", "internal error")));
        }
    }

    private void writeBinary(ChannelHandlerContext ctx, int status, byte[] data, String contentType, java.util.Map<String, String> extraHeaders) {
        FullHttpResponse resp = new DefaultFullHttpResponse(
                HttpVersion.HTTP_1_1,
                HttpResponseStatus.valueOf(status),
                Unpooled.wrappedBuffer(data));
        resp.headers().set(HttpHeaderNames.CONTENT_TYPE, contentType == null ? "application/octet-stream" : contentType);
        resp.headers().setInt(HttpHeaderNames.CONTENT_LENGTH, data.length);
        if (extraHeaders != null) extraHeaders.forEach((k, v) -> resp.headers().set(k, v));
        ctx.writeAndFlush(resp);
    }

    private void write(ChannelHandlerContext ctx, int status, String payload) {
        byte[] bytes = payload.getBytes(StandardCharsets.UTF_8);
        FullHttpResponse resp = new DefaultFullHttpResponse(
                HttpVersion.HTTP_1_1,
                HttpResponseStatus.valueOf(status),
                Unpooled.wrappedBuffer(bytes));
        resp.headers().set(HttpHeaderNames.CONTENT_TYPE, "application/json; charset=utf-8");
        resp.headers().setInt(HttpHeaderNames.CONTENT_LENGTH, bytes.length);
        ctx.writeAndFlush(resp);
    }
}