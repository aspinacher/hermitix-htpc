import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.sql.Connection;
import java.sql.DriverManager;
import java.sql.ResultSet;
import java.sql.ResultSetMetaData;
import java.sql.Statement;

/**
 * 通用 SQL 探针：执行 UTF-8 SQL 文件中的语句（以行尾分号分隔），打印结果网格或更新计数。
 *
 * <p>供索引治理四步门使用：sys.schema_redundant_indexes 识别、
 * performance_schema 使用计数观察、EXPLAIN 前后对比、SHOW INDEX 验证。
 *
 * <p>用法：
 * <pre>
 * javac -encoding UTF-8 -cp server/target/hermitix-media-server.jar -d server/target/idx-tools 部署脚本/SqlRun.java
 * java -cp "server/target/hermitix-media-server.jar;server/target/idx-tools" SqlRun \
 *   "jdbc:mysql://127.0.0.1:13306/hermitix_media?sslMode=PREFERRED&amp;allowPublicKeyRetrieval=true" hermitix hermitix &lt;sql文件&gt;
 * </pre>
 *
 * <p>exit 0 = 全部语句执行成功；exit 1 = 任一语句失败（打印首行原因）。
 */
public final class SqlRun {

    public static void main(String[] args) throws Exception {
        String url = args[0];
        String user = args.length > 1 ? args[1] : "hermitix";
        String pass = args.length > 2 ? args[2] : "hermitix";
        String sqlFile = args[3];
        String content = new String(Files.readAllBytes(Paths.get(sqlFile)), StandardCharsets.UTF_8);
        StringBuilder cur = new StringBuilder();
        try (Connection c = DriverManager.getConnection(url, user, pass); Statement st = c.createStatement()) {
            for (String line : content.split("\\R")) {
                String t = line.trim();
                if (t.isEmpty() || t.startsWith("--") || t.startsWith("#")) {
                    continue;
                }
                cur.append(line).append('\n');
                if (t.endsWith(";")) {
                    String stmt = cur.toString().trim();
                    run(st, stmt.substring(0, stmt.length() - 1));
                    cur.setLength(0);
                }
            }
            if (cur.toString().trim().length() > 0) {
                run(st, cur.toString().trim());
            }
        } catch (Exception e) {
            System.out.println("SQL_FAIL " + String.valueOf(e.getMessage()).lines().findFirst().orElse("?"));
            System.exit(1);
        }
        System.out.println("SQL_DONE");
    }

    private static void run(Statement st, String sql) throws Exception {
        System.out.println("---- " + (sql.length() > 120 ? sql.substring(0, 120) + "..." : sql));
        boolean has = st.execute(sql);
        if (!has) {
            System.out.println("updated=" + st.getUpdateCount());
            return;
        }
        try (ResultSet rs = st.getResultSet()) {
            ResultSetMetaData md = rs.getMetaData();
            int n = Math.min(md.getColumnCount(), 8);
            StringBuilder h = new StringBuilder();
            for (int i = 1; i <= n; i++) {
                h.append(md.getColumnLabel(i)).append(i < n ? "\t" : "");
            }
            System.out.println(h);
            int rows = 0;
            while (rs.next() && rows < 50) {
                StringBuilder r = new StringBuilder();
                for (int i = 1; i <= n; i++) {
                    r.append(rs.getString(i)).append(i < n ? "\t" : "");
                }
                System.out.println(r);
                rows++;
            }
            System.out.println("(" + rows + " rows)");
        }
    }

    private SqlRun() {
    }
}
