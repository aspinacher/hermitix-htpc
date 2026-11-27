import java.sql.Connection;
import java.sql.DriverManager;
import java.sql.ResultSet;
import java.sql.Statement;

/**
 * 数据库可达性检查：单次连接 + SELECT 1，供启动脚本在拉起服务端**之前**做门禁。
 *
 * <p>exit 0 = 可连接；exit 1 = 不可连接（打印首行原因）。
 *
 * 用法：
 * <pre>
 * java -cp server/target/hermitix-media-server.jar 部署脚本/DbCheck.java \
 *      "jdbc:mysql://127.0.0.1:13306/hermitix_media?sslMode=PREFERRED&allowPublicKeyRetrieval=true" hermitix hermitix
 * </pre>
 */
public final class DbCheck {

    public static void main(String[] args) {
        String url = args.length > 0 ? args[0]
                : "jdbc:mysql://127.0.0.1:13306/hermitix_media?sslMode=PREFERRED&allowPublicKeyRetrieval=true";
        String user = args.length > 1 ? args[1] : "hermitix";
        String pass = args.length > 2 ? args[2] : "hermitix";
        if (args.length == 2 && args[1].equals("--")) {
            user = "hermitix";
            pass = "hermitix";
        }
        try (Connection c = DriverManager.getConnection(url, user, pass);
             Statement st = c.createStatement();
             ResultSet rs = st.executeQuery("SELECT 1")) {
            System.out.println(rs.next() && rs.getInt(1) == 1 ? "DB_OK" : "DB_ODD");
        } catch (Exception e) {
            System.out.println("DB_FAIL " + String.valueOf(e.getMessage()).lines().findFirst().orElse("?"));
            System.exit(1);
        }
    }

    private DbCheck() {
    }
}