# 2026-07-10: 基础镜像地址**可整体指定**（受限网络用镜像代理；默认 Docker Hub）。
ARG BASE_IMAGE=library/eclipse-temurin:25-jre-noble
FROM ${BASE_IMAGE}
# SE-9：容器内置 ffmpeg（自动转码定时任务的执行依赖；noble=Ubuntu 24.04）
RUN apt-get update && apt-get install -y --no-install-recommends ffmpeg \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY dist/app.jar /app/app.jar
COPY dist/plugins /app/plugins
COPY application.yml /app/application.yml
ENV HERMIT_PORT=8080
ENV HERMIT_PLUGINS_DIR=/app/plugins
EXPOSE 8080
# 健康检查定义在 compose.yml（YAML 无 Dockerfile 转义层）
ENTRYPOINT ["java", "-jar", "/app/app.jar"]
