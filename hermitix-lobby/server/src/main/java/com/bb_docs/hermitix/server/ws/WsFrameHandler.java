package com.bb_docs.hermitix.server.ws;

import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.SimpleChannelInboundHandler;
import io.netty.handler.codec.http.websocketx.TextWebSocketFrame;
import io.netty.handler.codec.http.websocketx.WebSocketServerProtocolHandler;

/// WS 生命周期：握手完成 → 注册到广播表；断开 → 注销。客户端文本帧忽略（协议是服务端单向下发）。
public class WsFrameHandler extends SimpleChannelInboundHandler<TextWebSocketFrame> {
    @Override
    public void userEventTriggered(ChannelHandlerContext ctx, Object evt) throws Exception {
        if (evt instanceof WebSocketServerProtocolHandler.HandshakeComplete) {
            WsHub.register(ctx);
        }
        ctx.fireUserEventTriggered(evt);
    }

    @Override
    protected void channelRead0(ChannelHandlerContext ctx, TextWebSocketFrame frame) {
        // 单向下发协议：忽略客户端帧（保活可扩展为 pong）
    }

    @Override
    public void channelInactive(ChannelHandlerContext ctx) {
        WsHub.unregister(ctx);
    }
}