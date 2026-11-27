package com.bb_docs.hermitix.server.http;

import io.netty.bootstrap.ServerBootstrap;
import io.netty.channel.Channel;
import io.netty.channel.ChannelInitializer;
import io.netty.channel.ChannelPipeline;
import io.netty.channel.EventLoopGroup;
import io.netty.channel.nio.NioEventLoopGroup;
import io.netty.channel.socket.SocketChannel;
import io.netty.channel.socket.nio.NioServerSocketChannel;
import io.netty.handler.codec.http.HttpObjectAggregator;
import io.netty.handler.codec.http.HttpServerCodec;
import io.netty.handler.codec.http.websocketx.WebSocketServerProtocolHandler;
import io.netty.handler.codec.http.websocketx.extensions.compression.WebSocketServerCompressionHandler;
import io.netty.handler.stream.ChunkedWriteHandler;

/// Netty HTTP + WebSocket 服务器。
public class NettyServer {
    private final int port;
    private final Router router;
    private EventLoopGroup boss;
    private EventLoopGroup worker;
    private Channel channel;

    public NettyServer(int port, Router router) {
        this.port = port;
        this.router = router;
    }

    public void start() throws InterruptedException {
        boss = new NioEventLoopGroup(1);
        worker = new NioEventLoopGroup(Math.max(2, Runtime.getRuntime().availableProcessors()));
        var bootstrap = new ServerBootstrap()
                .group(boss, worker)
                .channel(NioServerSocketChannel.class)
                .childHandler(new ChannelInitializer<SocketChannel>() {
                    @Override
                    protected void initChannel(SocketChannel ch) {
                        ChannelPipeline p = ch.pipeline();
                        p.addLast(new HttpServerCodec());
                        p.addLast(new HttpObjectAggregator(8 * 1024 * 1024));
                        p.addLast(new ChunkedWriteHandler());
                        p.addLast(new WebSocketServerCompressionHandler());
                        p.addLast(new WebSocketServerProtocolHandler("/ws/sync", null, true));
                        p.addLast(new com.bb_docs.hermitix.server.ws.WsFrameHandler());
                        p.addLast(new HttpHandler(router));
                    }
                });
        channel = bootstrap.bind(port).sync().channel();
        System.out.println("[netty] listening on :" + port);
    }

    public void stop() {
        if (channel != null) channel.close();
        if (boss != null) boss.shutdownGracefully();
        if (worker != null) worker.shutdownGracefully();
    }
}