package com.bb_docs.poca;

import android.app.Activity;
import android.os.Bundle;
import android.widget.TextView;
import android.graphics.Typeface;
import android.util.Log;

public class MainActivity extends Activity {
    static {
        System.loadLibrary("poc_android_jni");
    }

    public native String redactSecrets(String input);

    private TextView tv;

    /// UI 更新（命名类：规避 d8 对双重匿名类的 NPE）
    private static class SetText implements Runnable {
        private final TextView tv;
        private final String msg;
        SetText(TextView tv, String msg) { this.tv = tv; this.msg = msg; }
        public void run() { tv.append(msg); }
    }

    /// 服务端版本拉取线程（adb reverse tcp:8082 或局域网直连）
    private static class NetFetch extends Thread {
        private final TextView tv;
        NetFetch(TextView tv) { this.tv = tv; }
        public void run() {
            String body;
            try {
                java.net.URL u = new java.net.URL("http://127.0.0.1:8082/api/meta/version");
                java.net.HttpURLConnection c = (java.net.HttpURLConnection) u.openConnection();
                c.setConnectTimeout(4000);
                c.setReadTimeout(4000);
                java.io.BufferedReader br = new java.io.BufferedReader(new java.io.InputStreamReader(c.getInputStream()));
                body = br.readLine();
                br.close();
            } catch (Exception e) {
                body = "UNREACHABLE (" + e.getMessage() + ")";
            }
            Log.i("POCA", "server-fetch: " + body);
            tv.post(new SetText(tv, "\n\nserver: " + body));
        }
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        tv = new TextView(this);
        tv.setTypeface(Typeface.MONOSPACE);
        tv.setTextSize(15f);
        String out;
        try {
            String input = "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.token.signature  key=0123456789abcdef0123456789abcdef";
            String red = redactSecrets(input);
            out = "PoC-A v3: real hermit-core on Android" +
                  "\n\ninput :" + input +
                  "\n\noutput:" + red +
                  "\n\n(hermit_core::redact via JNI)";
        } catch (Throwable t) {
            out = "native FAILED: " + t;
        }
        tv.setText(out);
        setContentView(tv);
        new NetFetch(tv).start();
    }
}