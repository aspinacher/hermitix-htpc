# hermit-gm → hermitix-lobby 服务端（JDK 25 运行时）
FROM docker.m.daocloud.io/library/eclipse-temurin:25-jre-alpine
WORKDIR /app
COPY target/hermitix-lobby-server-0.1.0.jar app.jar
EXPOSE 8080
ENTRYPOINT ["java", "-Djava.net.preferIPv4Stack=true", "-jar", "app.jar"]