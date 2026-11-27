import java.sql.Connection;
import java.sql.DriverManager;
import java.sql.ResultSet;
import java.sql.Statement;

/**
 * JDBC 连接探针：对比不通过 URL 组合，定位 MySQL 8.4 + mysql-connector-j 的连接参数。
 *
 * 用法：
 *   java -cp server/target/hermitix-media-server.jar 部署脚本/JdbcProbe.java "jdbc:mysql://127.0.0.1:13306/hermitix_media" hermitix hermitix
 */
public class JdbcProbe {

    public static void main(String[] args) {
        String base = args.length > 0 ? args[0] : "jdbc:mysql://127.0.0.1:13306/hermitix_media";
        String user = args.length > 1 ? args[1] : "hermitix";
        String pass = args.length > 2 ? args[2] : "hermitix";

        String[] variants = {
                "原样",
                "&sslMode=DISABLED",
                "&allowPublicKeyRetrieval=true",
                "&sslMode=PREFERRED",
                "&sslMode=DISABLED&allowPublicKeyRetrieval=true",
                "&useSSL=false&serverTimezone=Asia/Shanghai"
        };

        for (String v : variants) {
            String url = base + "?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai" + v;
            long t0 = System.currentTimeMillis();
            String result;
            try (Connection c = DriverManager.getConnection(url, user, pass);
                 Statement st = c.createStatement();
                 ResultSet rs = st.executeQuery("SELECT VERSION()")) {
                rs.next();
                result = "OK version=" + rs.getString(1) + " (" + (System.currentTimeMillis() - t0) + "ms)";
            } catch (Exception e) {
                result = "FAIL " + e.getClass().getSimpleName() + ": " + String.valueOf(e.getMessage()).lines().findFirst().orElse("");
            }
            System.out.println("  " + pad(v, 60) + " -> " + result);
            System.out.flush();
        }
    }

    private static String pad(String s, int n) {
        StringBuilder sb = new StringBuilder(s);
        while (sb.length() < n) sb.append(' ');
        return sb.toString();
    }
}