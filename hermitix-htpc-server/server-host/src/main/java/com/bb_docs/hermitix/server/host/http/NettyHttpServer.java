package com.bb_docs.hermitix.server.host.http;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.BodyReads;
import com.bb_docs.hermitix.server.api.http.Envelope;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import io.netty.buffer.Unpooled;
import io.netty.channel.ChannelFutureListener;
import io.netty.channel.ChannelInitializer;
import io.netty.channel.ChannelOption;
import io.netty.channel.socket.SocketChannel;
import io.netty.channel.socket.nio.NioServerSocketChannel;
import io.netty.handler.codec.http.DefaultFullHttpResponse;
import io.netty.handler.codec.http.FullHttpRequest;
import io.netty.handler.codec.http.FullHttpResponse;
import io.netty.handler.codec.http.HttpHeaderNames;
import io.netty.handler.codec.http.HttpObjectAggregator;
import io.netty.handler.codec.http.HttpResponseStatus;
import io.netty.handler.stream.ChunkedWriteHandler;
import io.netty.handler.codec.http.websocketx.extensions.compression.WebSocketServerCompressionHandler;
import io.netty.handler.codec.http.websocketx.WebSocketServerProtocolConfig;
import io.netty.handler.codec.http.websocketx.WebSocketServerProtocolHandler;
import io.netty.handler.codec.http.HttpServerCodec;
import io.netty.handler.codec.http.HttpUtil;
import io.netty.buffer.ByteBuf;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.SimpleChannelInboundHandler;
import io.netty.channel.nio.NioEventLoopGroup;
import io.netty.bootstrap.ServerBootstrap;

import java.net.URI;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.TimeUnit;

/** Netty 宿主（01 §2.2）：固定基础链 + 路由分发 + 信封/traceId + 优雅停机。 */
public final class NettyHttpServer {

    private static final org.slf4j.Logger LOG = org.slf4j.LoggerFactory.getLogger(NettyHttpServer.class);

    /** WS 升级握手默认单帧负载上限（与旧 3 参构造默认一致，65536）。 */
    private static final int WS_MAX_FRAME_PAYLOAD = 65536;

    private final int port;
    private final RouterImpl router;
    private NioEventLoopGroup boss;
    private NioEventLoopGroup worker;

    public NettyHttpServer(int port, RouterImpl router) {
        this.port = port;
        this.router = router;
    }

    public int start() throws InterruptedException {
        boss = new NioEventLoopGroup(1);
        worker = new NioEventLoopGroup(Math.max(2, Runtime.getRuntime().availableProcessors()));
        ServerBootstrap bootstrap = new ServerBootstrap();
        bootstrap.group(boss, worker)
                .channel(NioServerSocketChannel.class)
                .option(ChannelOption.SO_BACKLOG, 256)
                .childOption(ChannelOption.SO_KEEPALIVE, true)
                .childHandler(new ChannelInitializer<SocketChannel>() {
                    @Override
                    protected void initChannel(SocketChannel ch) {
                        ch.pipeline().addLast(
                                new HttpServerCodec(),
                                // D38：聚合上限须 ≥ 最大业务上传声明（book upload.max-bytes=100MB，
                                // vision/docs=50MB）。原 16MB 会把 16~100MB 的 raw body 上传静默
                                // 截断在 Netty 层（TooLongFrame→413/连接重置），业务上限校验
                                // （BookEndpoints:65 / VisionUploadService:70 / DocsEndpoints:76）
                                // 永远不可达——按 50/100MB 设计的能力被静默压缩到 16MB。
                                // 取 128MB=book 100MB 上限+协议余量；media 大文件走 presign 直传
                                // S3 不经此链。威胁模型=家庭内网（mDNS+PIN 配对），128MB/连接聚合
                                // 适度；超业务上限的请求仍由端点业务校验以统一错误码拒绝。
                                // 上限值与 BodyReads.MAX_RAW_BYTES 同源（07 §3.4 P1-4 收敛单一常量）。
                                new HttpObjectAggregator((int) BodyReads.MAX_RAW_BYTES),
                                new ChunkedWriteHandler());
                        List<RouterImpl.Route> wsRoutes = router.wsRoutes();
                        if (!wsRoutes.isEmpty()) {
                            ch.pipeline().addLast(new WebSocketServerCompressionHandler());
                            // 单一升级 handler：全部 WS 路由公共前缀 + checkStartsWith
                            //（前缀边界校验认前缀后一个字符为 / 或 ?，?query 握手天然放行）；
                            // 多路由分派交给 WsDispatcher 按握手 URI 路径匹配 WsHandler。
                            WebSocketServerProtocolConfig wsConfig = WebSocketServerProtocolConfig.newBuilder()
                                    .websocketPath(wsUpgradePrefix(wsRoutes))
                                    .subprotocols(null)
                                    .allowExtensions(true)
                                    .maxFramePayloadLength(WS_MAX_FRAME_PAYLOAD)
                                    .checkStartsWith(true)
                                    .build();
                            ch.pipeline().addLast(new WebSocketServerProtocolHandler(wsConfig));
                            ch.pipeline().addLast(new WsDispatcher(router));
                        }
                        ch.pipeline().addLast(new HttpServerHandler());
                    }
                });
        return ((io.netty.channel.socket.nio.NioServerSocketChannel) bootstrap.bind(port).sync().channel())
                .localAddress().getPort();
    }

    public void stop() {
        if (boss != null) {
            boss.shutdownGracefully(0, 2, TimeUnit.SECONDS);
        }
        if (worker != null) {
            worker.shutdownGracefully(0, 2, TimeUnit.SECONDS);
        }
    }

    /**
     * 计算全部 WS 路由模板的公共前缀（裁到最后一个 '/' 段边界），作为单一升级 handler 的 websocketPath。
     *
     * <p>checkStartsWith 的边界校验要求前缀后一个字符是 '/' 或 '?'，故前缀自身不得以 '/' 结尾
     *（否则子路径误判）。路由无共享目录段（退化）时回退首个路由完整模板——绝不用 "/" 前缀，
     * 避免劫持全部普通 HTTP。
     */
    static String wsUpgradePrefix(List<RouterImpl.Route> wsRoutes) {
        String common = null;
        for (RouterImpl.Route route : wsRoutes) {
            String template = route.template();
            common = (common == null) ? template : longestCommonPrefix(common, template);
        }
        if (common == null) {
            common = "";
        }
        int lastSlash = common.lastIndexOf('/');
        String prefix = lastSlash > 0 ? common.substring(0, lastSlash) : common;
        if (prefix.length() < 2 || !allUnderPrefix(wsRoutes, prefix)) {
            prefix = wsRoutes.get(0).template();
        }
        return prefix;
    }

    private static boolean allUnderPrefix(List<RouterImpl.Route> wsRoutes, String prefix) {
        for (RouterImpl.Route route : wsRoutes) {
            if (!underPrefix(route.template(), prefix)) {
                return false;
            }
        }
        return true;
    }

    /** 与 Netty checkNextUri 同口径的边界语义：模板等于前缀，或前缀后一个字符是 '/'。 */
    private static boolean underPrefix(String template, String prefix) {
        if (!template.startsWith(prefix)) {
            return false;
        }
        return template.length() == prefix.length() || template.charAt(prefix.length()) == '/';
    }

    private static String longestCommonPrefix(String a, String b) {
        int n = Math.min(a.length(), b.length());
        int i = 0;
        while (i < n && a.charAt(i) == b.charAt(i)) {
            i++;
        }
        return a.substring(0, i);
    }

    private final class HttpServerHandler extends SimpleChannelInboundHandler<FullHttpRequest> {

        @Override
        protected void channelRead0(ChannelHandlerContext ctx, FullHttpRequest request) {
            URI uri = URI.create(request.uri());
            String query = uri.getQuery();
            Map<String, String> headers = new java.util.HashMap<>();
            request.headers().forEach(e -> headers.put(e.getKey().toLowerCase(Locale.ROOT), e.getValue()));
            byte[] body = new byte[request.content().readableBytes()];
            request.content().readBytes(body);

            String traceId = headers.getOrDefault("x-trace-id", UUID.randomUUID().toString());
            HttpRequest req = new HttpRequest(request.method().name(), uri.getPath(), query, headers, Map.of(), body);
            HttpExchangeImpl exchange = new HttpExchangeImpl(req, Map.of(), traceId);
            HttpExchange bound = exchange;
            try {
                router.dispatch(bound);
                writeResponse(ctx, exchange, request);
            } catch (ApiException e) {
                exchange.responseImpl().error(Envelope.error(e.code(), e.getMessage(), traceId), e.httpStatus());
                writeResponse(ctx, exchange, request);
            } catch (Exception e) {
                LOG.error("请求处理异常: {} {} traceId={}", exchange.request().method(), uri.getPath(), traceId, e);
                exchange.responseImpl().error(Envelope.error(ErrorCode.INTERNAL, "服务端内部错误", traceId), 500);
                writeResponse(ctx, exchange, request);
            }
        }

        /** 自审：安全响应头（轮 222）——nosniff 防 MIME 嗅探（docs 编辑器等同源 HTML 面），
     *  DENY 帧嵌套防点击劫持。LAN 部署下纵深防御的一层。 */
    private static void addSecurityHeaders(io.netty.handler.codec.http.HttpResponse out) {
        addSecurityHeaders(out, "");
    }

    /** 第299轮·媒体页 CSP 修复：/player 增 media-src——hls.js MediaSource blob: 与跨域预签名直链
     *  （S3_PUBLIC_ENDPOINT 可跨机部署，origin 不固定）此前同被 default-src 'self' 拦截
     *  （dev01 实证：console「Loading media from 'blob:…' violates …」+ MEDIA_ELEMENT_ERROR code=4，
     *  浏览器侧播链全灭）。media 风险面低于 script-src；http/https 通配为播链必需（预签名端点 origin 可配）；
     *  仅 /player 文档放宽，/console 等其余页面保持原严格 CSP（零改动）。 */
    private static void addSecurityHeaders(io.netty.handler.codec.http.HttpResponse out, String requestPath) {
        out.headers().set("X-Content-Type-Options", "nosniff");
        out.headers().set("X-Frame-Options", "DENY");
        // 自审：CSP（轮 223）——默认 self；样式放行内联（BlockNote/React style 属性）；
        // 图片放行 data:/blob:（编辑器图片插入）；禁外部脚本/框架/对象
        boolean mediaPage = "/player".equals(requestPath);
        out.headers().set("Content-Security-Policy",
                "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; "
                        + "img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; "
                        + (mediaPage ? "media-src 'self' blob: http: https:; " : "")
                        + "object-src 'none'; base-uri 'self'; form-action 'self'");
        // ㊿+43轮：sec-baseline-audit #9——Referrer-Policy 缺失（预签名 URL 含签名 query，
        // 外跳时经 Referer 头泄露）→ no-referrer 全站默认（LAN 自用无跨站统计需求）。
        out.headers().set("Referrer-Policy", "no-referrer");
    }

    private void writeResponse(ChannelHandlerContext ctx, HttpExchangeImpl exchange, FullHttpRequest request) {
            HttpResponseImpl resp = exchange.responseImpl();
            if (resp.isNoContent()) {
                FullHttpResponse out = new DefaultFullHttpResponse(
                        io.netty.handler.codec.http.HttpVersion.HTTP_1_1, HttpResponseStatus.NO_CONTENT);
                out.headers().set(HttpHeaderNames.CONTENT_LENGTH, 0);
                addSecurityHeaders(out, exchange.request().path());
                ctx.writeAndFlush(out);
                return;
            }
            boolean head = exchange.request().method().equals("HEAD");
            ByteBuf content = head ? Unpooled.EMPTY_BUFFER : Unpooled.wrappedBuffer(resp.body());
            FullHttpResponse out = new DefaultFullHttpResponse(
                    io.netty.handler.codec.http.HttpVersion.HTTP_1_1,
                    HttpResponseStatus.valueOf(resp.status()),
                    content);
            out.headers().set(HttpHeaderNames.CONTENT_TYPE, resp.contentType());
            out.headers().set(HttpHeaderNames.CONTENT_LENGTH, head ? 0 : resp.body().length);
            out.headers().set("x-trace-id", exchange.traceId());
            // ㊿+41轮：插件附加头先写、安全头最后设——安全头为最终权威（sec-baseline-audit #7：
            // 原顺序 addSecurityHeaders 在前，插件同名头可覆盖安全头）。
            resp.headers().forEach((k, v) -> out.headers().set(k, v));
            addSecurityHeaders(out, exchange.request().path());
            boolean keepAlive = HttpUtil.isKeepAlive(request);
            HttpUtil.setKeepAlive(out, keepAlive);
            if (!keepAlive) {
                ctx.writeAndFlush(out).addListener(ChannelFutureListener.CLOSE);
            } else {
                ctx.writeAndFlush(out);
            }
        }

        @Override
        public void exceptionCaught(ChannelHandlerContext ctx, Throwable cause) {
            ctx.close();
        }
    }
}
