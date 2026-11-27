package com.bb_docs.hermitix.media.net;

import io.netty.buffer.Unpooled;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.SimpleChannelInboundHandler;
import io.netty.handler.codec.http.DefaultFullHttpResponse;
import io.netty.handler.codec.http.DefaultHttpContent;
import io.netty.handler.codec.http.DefaultHttpResponse;
import io.netty.handler.codec.http.FullHttpRequest;
import io.netty.handler.codec.http.HttpHeaderNames;
import io.netty.handler.codec.http.HttpHeaderValues;
import io.netty.handler.codec.http.HttpMethod;
import io.netty.handler.codec.http.HttpResponseStatus;
import io.netty.handler.codec.http.HttpVersion;
import io.netty.handler.codec.http.LastHttpContent;
import io.netty.handler.codec.http.HttpUtil;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.io.InputStream;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ExecutorService;

/**
 * Netty 请求处理器：JSON 响应同步写出；视频流在独立 IO 线程池打开并分块写出，
 * 避免阻塞事件循环（保证多客户端并发播放时的流畅度）。
 */
public final class HttpServerHandler extends SimpleChannelInboundHandler<FullHttpRequest> {

    private static final Logger log = LoggerFactory.getLogger(HttpServerHandler.class);
    private static final int CHUNK = 64 * 1024;

    private final HttpRouter router;
    private final ExecutorService io;

    public HttpServerHandler(HttpRouter router, ExecutorService io) {
        this.router = router;
        this.io = io;
    }

    @Override
    protected void channelRead0(ChannelHandlerContext ctx, FullHttpRequest req) {
        try {
            String uri = req.uri();
            String path = uri;
            String query = null;
            int qi = uri.indexOf('?');
            if (qi >= 0) {
                path = uri.substring(0, qi);
                query = uri.substring(qi + 1);
            }

            Map<String, List<String>> headers = new LinkedHashMap<>();
            for (Map.Entry<String, String> e : req.headers()) {
                if (e.getKey() == null) {
                    continue;
                }
                headers.computeIfAbsent(e.getKey().toLowerCase(Locale.ROOT), k -> new ArrayList<>()).add(e.getValue());
            }

            byte[] body = new byte[req.content().readableBytes()];
            if (body.length > 0) {
                req.content().getBytes(req.content().readerIndex(), body);
            }

            HttpMethod method = req.method();
            Reply reply = router.handle(method, path, query, headers, body, clientIpOf(ctx));
            if (reply.stream() == null) {
                writeFull(ctx, reply);
            } else {
                writeStream(ctx, req, reply);
            }
        } catch (Throwable t) {
            log.warn("处理请求失败: {}", t.toString());
            writeError(ctx, HttpResponseStatus.INTERNAL_SERVER_ERROR, "请求处理失败");
        }
    }

    /** 客户端 IP（去端口）；remoteAddress 形如 /127.0.0.1:52344 或 IPv6 /0:0:0:0:0:0:0:1:52344 */
    private static String clientIpOf(ChannelHandlerContext ctx) {
        String s = String.valueOf(ctx.channel().remoteAddress());
        int i = s.lastIndexOf(':');
        String host = i > 0 ? s.substring(0, i) : s;
        return host.startsWith("/") ? host.substring(1) : host;
    }

    private void writeFull(ChannelHandlerContext ctx, Reply reply) {
        byte[] b = reply.body() == null ? new byte[0] : reply.body();
        DefaultFullHttpResponse resp = new DefaultFullHttpResponse(
                HttpVersion.HTTP_1_1, HttpResponseStatus.valueOf(reply.status()), Unpooled.copiedBuffer(b));
        resp.headers().set(HttpHeaderNames.CONTENT_TYPE, reply.contentType());
        resp.headers().setInt(HttpHeaderNames.CONTENT_LENGTH, b.length);
        reply.headers().forEach((k, v) -> resp.headers().set(k, v));
        ctx.writeAndFlush(resp);
    }

    private void writeStream(ChannelHandlerContext ctx, FullHttpRequest req, Reply reply) {
        io.submit(() -> {
            try {
                Reply.OpenedStream os = reply.stream().open();
                // 响应头在事件循环写出，数据分块可在 IO 线程写出（Netty 线程安全）
                ctx.executor().submit(() -> {
                    DefaultHttpResponse resp = new DefaultHttpResponse(HttpVersion.HTTP_1_1,
                            HttpResponseStatus.valueOf(reply.status()));
                    os.headers().forEach((k, v) -> resp.headers().set(k, v));
                    // 长度已知时给出准确的 Content-Length：播放器据此显示进度、判断 seek 边界；
                    // HEAD 探测依赖它拿到文件大小。未知长度才退化为 chunked。
                    if (os.length() >= 0 && !resp.headers().contains(HttpHeaderNames.CONTENT_LENGTH)) {
                        resp.headers().set(HttpHeaderNames.CONTENT_LENGTH, os.length());
                    } else if (!resp.headers().contains(HttpHeaderNames.TRANSFER_ENCODING)
                            && !resp.headers().contains(HttpHeaderNames.CONTENT_LENGTH)) {
                        resp.headers().set(HttpHeaderNames.TRANSFER_ENCODING, HttpHeaderValues.CHUNKED);
                    }
                    ctx.write(resp);
                    if (reply.headOnly()) {
                        ctx.writeAndFlush(LastHttpContent.EMPTY_LAST_CONTENT);
                    }
                });

                if (!reply.headOnly()) {
                    byte[] buf = new byte[CHUNK];
                    int n;
                    try (InputStream in = os.in()) {
                        while ((n = in.read(buf)) > 0) {
                            ctx.writeAndFlush(new DefaultHttpContent(Unpooled.copiedBuffer(buf, 0, n)));
                        }
                    }
                    ctx.writeAndFlush(LastHttpContent.EMPTY_LAST_CONTENT);
                } else if (os.in() != null) {
                    os.in().close();
                }
            } catch (Throwable t) {
                String r = firstHeader(req);
                log.warn("流式传输失败 range={} : {}", r, t.toString());
                ctx.executor().submit(() -> writeError(ctx, HttpResponseStatus.INTERNAL_SERVER_ERROR, "流传输失败"));
            }
        });
    }

    private String firstHeader(FullHttpRequest req) {
        String v = req.headers().get(HttpHeaderNames.RANGE);
        return v == null ? "-" : v;
    }

    private void writeError(ChannelHandlerContext ctx, HttpResponseStatus status, String message) {
        byte[] b = ("{\"code\":" + status.code() + ",\"message\":\"" + message + "\"}")
                .getBytes(java.nio.charset.StandardCharsets.UTF_8);
        DefaultFullHttpResponse resp = new DefaultFullHttpResponse(
                HttpVersion.HTTP_1_1, status, Unpooled.copiedBuffer(b));
        resp.headers().set(HttpHeaderNames.CONTENT_TYPE, "application/json; charset=utf-8");
        resp.headers().setInt(HttpHeaderNames.CONTENT_LENGTH, b.length);
        ctx.writeAndFlush(resp);
    }

    @Override
    public void exceptionCaught(ChannelHandlerContext ctx, Throwable cause) {
        log.warn("通道异常: {}", cause.toString());
        ctx.close();
    }

    @Override
    public void channelInactive(ChannelHandlerContext ctx) throws Exception {
        super.channelInactive(ctx);
    }
}