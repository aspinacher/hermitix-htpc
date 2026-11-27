package com.bb_docs.poca;

import android.app.Activity;
import android.os.Bundle;
import android.widget.TextView;
import android.graphics.Typeface;

public class MainActivity extends Activity {
    static {
        System.loadLibrary("poc_a_android");
    }

    public native String pocNormalize(String input);

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        TextView tv = new TextView(this);
        tv.setTypeface(Typeface.MONOSPACE);
        tv.setTextSize(16f);
        String out;
        try {
            String rust = pocNormalize("  Super  Mario  World  ");
            out = "PoC-A: Rust core on Android" +
                  "\n\nnative call OK" +
                  "\nnormalize(\"  Super  Mario  World  \")" +
                  "\n  = " + rust +
                  "\n\n(Rust cdylib loaded via JNI)";
        } catch (Throwable t) {
            out = "native call FAILED: " + t;
        }
        tv.setText(out);
        setContentView(tv);
    }
}