package dev.hypercraft.agent;

import java.util.ArrayList;
import java.util.List;

/**
 * Lightweight verification harness for hypercraft-agent.jar.
 * Run with:
 *   java -javaagent:dist/hypercraft-agent.jar=intervalMs=300,softGcThreshold=88,enableSoftGc=true,quiet=false -cp build/test-classes dev.hypercraft.agent.TestMain
 */
public final class TestMain {

    public static void main(String[] args) throws Exception {
        long durationMs = 1500L;
        if (args.length > 0) {
            try {
                durationMs = Long.parseLong(args[0]);
            } catch (NumberFormatException ignored) {
                // Keep default
            }
        }

        List<byte[]> scratch = new ArrayList<byte[]>();
        long end = System.currentTimeMillis() + durationMs;
        while (System.currentTimeMillis() < end) {
            scratch.add(new byte[256 * 1024]);
            if (scratch.size() > 16) {
                scratch.clear();
            }
            Thread.sleep(100L);
        }
    }
}
