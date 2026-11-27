package com.bb_docs.hermitix.media.net;

import io.netty.bootstrap.ServerBootstrap;
import io.netty.channel.Channel;
import io.netty.channel.ChannelInitializer;
import io.netty.channel.ChannelOption;
import io.netty.channel.nio.NioEventLoopGroup;
import io.netty.channel.socket.nio.NioServerSocketChannel;
import io.netty.handler.codec.http.HttpObjectAggregator;
import io.netty.handler.codec.http.HttpServerCodec;
import io.netty.handler.stream.ChunkedWriteHandler;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;

/** Netty 服务器装配 */
public final class HttpNettyServer implements AutoCloseable {

    private static final Logger log = LoggerFactory.getLogger(HttpNettyServer.class);

    private final Services svc;
    private final Channel channel;
    private final NioEventLoopGroup bossGroup;
    private final NioEventLoopGroup workerGroup;
    private final ExecutorService ioPool;

    public HttpNettyServer(Services svc) {
        this.svc = svc;
        this.bossGroup = new NioEventLoopGroup(1);
        this.workerGroup = new NioEventLoopGroup(Math.max(2, svc.cfg.ioThreads()));
        this.ioPool = Executors.newFixedThreadPool(Math.max(4, svc.cfg.ioThreads()));

        try {
            HttpRouter router = new HttpRouter(svc);
            ServerBootstrap bootstrap = new ServerBootstrap();
            bootstrap.group(bossGroup, workerGroup)
                    .channel(NioServerSocketChannel.class)
                    .option(ChannelOption.SO_BACKLOG, 256)
                    .childOption(ChannelOption.SO_KEEPALIVE, true)
                    .childHandler(new ChannelInitializer<Channel>() {
                        @Override
                        protected void initChannel(Channel ch) {
                            ch.pipeline().addLast(new HttpServerCodec());
                            ch.pipeline().addLast(new HttpObjectAggregator(65536));
                            ch.pipeline().addLast(new ChunkedWriteHandler());
                            ch.pipeline().addLast(new HttpServerHandler(router, ioPool));
                        }
                    });
            this.channel = bootstrap.bind(svc.cfg.serverPort()).sync().channel();
            log.info("Netty HTTP 服务已监听 {}", svc.cfg.serverPort());
        } catch (Exception e) {
            close();
            throw new IllegalStateException("启动 Netty 服务器失败: " + e.getMessage(), e);
        }
    }

    public void awaitClose() {
        try {
            channel.closeFuture().sync();
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }

    @Override
    public void close() {
        try { if (channel != null) channel.close().sync(); } catch (Exception ignored) { }
        bossGroup.shutdownGracefully(0, 1, TimeUnit.SECONDS);
        workerGroup.shutdownGracefully(0, 1, TimeUnit.SECONDS);
        ioPool.shutdown();
    }
}