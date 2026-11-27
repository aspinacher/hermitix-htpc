# 构建阶段：JDK 25 + Maven
FROM maven:3.9-eclipse-temurin-25 AS build
WORKDIR /build
COPY pom.xml .
RUN mvn -B -q dependency:go-offline
COPY src ./src
RUN mvn -B -q clean package -DskipTests

# 运行阶段：JRE 25
FROM eclipse-temurin:25-jre
WORKDIR /app
COPY --from=build /build/target/hermitix-media-server.jar /app/app.jar
EXPOSE 8080
ENTRYPOINT ["java", "-jar", "/app/app.jar"]