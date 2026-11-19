# 运行时装配镜像（P0-08）：jar 与插件由宿主机 scripts/build.ps1 产出到 dist/（Hub 不可直连时的本地化策略）
FROM eclipse-temurin:25-jre-noble
WORKDIR /app
COPY dist/app.jar /app/app.jar
COPY dist/plugins /app/plugins
COPY application.yml /app/application.yml
ENV HERMIT_PORT=8080
ENV HERMIT_PLUGINS_DIR=/app/plugins
EXPOSE 8080
# 健康检查定义在 compose.yml（YAML 无 Dockerfile 转义层）
ENTRYPOINT ["java", "-jar", "/app/app.jar"]
