package com.bb_docs.hermitix.server.host.http;

import com.bb_docs.hermitix.server.api.http.WsSession;
import io.netty.channel.ChannelHandlerContext;

/** 宿主持有的 WS 会话（插件侧只见 api 的 WsSession）。 */
public final class WsSessionImpl implements WsSession {

    private ChannelHandlerContext ctx;
    private final String sessionId;
    private String authToken;
    private String userId;

    public WsSessionImpl(String sessionId) {
        this.sessionId = sessionId;
    }

    void bind(ChannelHandlerContext ctx) {
        this.ctx = ctx;
    }

    void userId(String userId) {
        this.userId = userId;
    }

    @Override
    public String sessionId() {
        return sessionId;
    }

    @Override
    public String authToken() {
        return authToken;
    }

    /** 宿主在握手时记录握手 token 与（可选）插件判定的用户 id。 */
    void bindAuth(String token, String userId) {
        this.authToken = token;
        this.userId = userId;
    }

    @Override
    public void setUserId(String userId) {
        this.userId = userId;
    }

    @Override
    public String userId() {
        return userId;
    }

    @Override
    public void send(String text) {
        if (ctx.channel().isActive()) {
            ctx.writeAndFlush(new io.netty.handler.codec.http.websocketx.TextWebSocketFrame(text));
        }
    }

    @Override
    public void close() {
        ctx.close();
    }
}
