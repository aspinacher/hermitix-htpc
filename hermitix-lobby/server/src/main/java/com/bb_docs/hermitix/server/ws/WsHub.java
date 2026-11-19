package com.bb_docs.hermitix.server.ws;

import io.netty.channel.Channel;
import io.netty.channel.ChannelHandlerContext;
import io.netty.handler.codec.http.websocketx.TextWebSocketFrame;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/// WebSocket 连接注册表与广播。
public final class WsHub {
    private static final Set<Channel> CHANNELS = ConcurrentHashMap.newKeySet();

    private WsHub() {}

    public static void register(ChannelHandlerContext ctx) {
        CHANNELS.add(ctx.channel());
    }

    public static void unregister(ChannelHandlerContext ctx) {
        CHANNELS.remove(ctx.channel());
    }

    public static void broadcast(String event, String payload) {
        var frame = new TextWebSocketFrame(event + "|" + payload);
        for (var ch : CHANNELS) {
            if (ch.isActive()) {
                ch.writeAndFlush(frame.retainedDuplicate());
            }
        }
    }
}