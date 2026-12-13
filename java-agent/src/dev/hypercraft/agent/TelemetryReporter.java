package dev.hypercraft.agent;

import java.lang.management.GarbageCollectorMXBean;
import java.lang.management.ManagementFactory;
import java.lang.management.MemoryMXBean;
import java.lang.management.MemoryUsage;
import java.lang.management.OperatingSystemMXBean;
import java.lang.management.RuntimeMXBean;
import java.lang.management.ThreadMXBean;
import java.lang.reflect.Method;
import java.util.List;
import java.util.Locale;

/**
 * Daemon telemetry reporter that periodically collects JVM memory, GC, thread,
 * and CPU metrics via JMX and emits single-line JSON prefixed with
 * {@code [HYPERCRAFT_TELEMETRY] } to stdout.
 */
public final class TelemetryReporter implements Runnable {

    public static final String TELEMETRY_PREFIX = "[HYPERCRAFT_TELEMETRY] ";
    private static final double BYTES_PER_MB = 1024.0 * 1024.0;

    private final long intervalMs;
    private final MemoryOptimizer memoryOptimizer;
    private final MemoryMXBean memoryBean;
    private final ThreadMXBean threadBean;
    private final RuntimeMXBean runtimeBean;
    private final OperatingSystemMXBean osBean;
    private final Method processCpuLoadMethod;
    private final Method systemCpuLoadMethod;

    private volatile boolean running = true;
    private Thread workerThread;

    public TelemetryReporter(long intervalMs, MemoryOptimizer memoryOptimizer) {
        this.intervalMs = Math.max(100L, intervalMs);
        this.memoryOptimizer = memoryOptimizer;
        this.memoryBean = ManagementFactory.getMemoryMXBean();
        this.threadBean = ManagementFactory.getThreadMXBean();
        this.runtimeBean = ManagementFactory.getRuntimeMXBean();
        this.osBean = ManagementFactory.getOperatingSystemMXBean();
        this.processCpuLoadMethod = resolveCpuMethod(this.osBean, "getProcessCpuLoad");
        Method sysCpu = resolveCpuMethod(this.osBean, "getCpuLoad");
        if (sysCpu == null) {
            sysCpu = resolveCpuMethod(this.osBean, "getSystemCpuLoad");
        }
        this.systemCpuLoadMethod = sysCpu;
    }

    /**
     * Resolves a public method from {@code com.sun.management.OperatingSystemMXBean}
     * using the public exported interface so invocation succeeds cleanly on Java 8
     * through Java 25 without requiring {@code --add-opens}.
     */
    private static Method resolveCpuMethod(OperatingSystemMXBean bean, String methodName) {
        if (bean == null) {
            return null;
        }
        try {
            Class<?> sunOsClass = Class.forName("com.sun.management.OperatingSystemMXBean");
            if (sunOsClass.isInstance(bean)) {
                return sunOsClass.getMethod(methodName);
            }
        } catch (Throwable ignored) {
            // Non-HotSpot JVM or jdk.management module unavailable
        }
        return null;
    }

    public synchronized void start() {
        if (workerThread != null) {
            return;
        }
        Thread thread = new Thread(this, "HyperCraft-Telemetry");
        thread.setDaemon(true);
        thread.setPriority(Math.max(Thread.MIN_PRIORITY, Thread.NORM_PRIORITY - 1));
        this.workerThread = thread;
        thread.start();
    }

    public synchronized void stop() {
        running = false;
        if (workerThread != null) {
            workerThread.interrupt();
        }
    }

    @Override
    public void run() {
        while (running) {
            try {
                emitSample();
            } catch (Throwable ignored) {
                // Never allow telemetry errors to disrupt the host JVM
            }

            if (!running) {
                break;
            }

            try {
                Thread.sleep(intervalMs);
            } catch (InterruptedException e) {
                if (!running) {
                    break;
                }
            }
        }
    }

    private void emitSample() {
        long timestampMs = System.currentTimeMillis();
        long uptimeMs = runtimeBean.getUptime();

        MemoryUsage heap = memoryBean.getHeapMemoryUsage();
        MemoryUsage nonHeap = memoryBean.getNonHeapMemoryUsage();

        long heapUsedBytes = Math.max(0L, heap.getUsed());
        long heapCommittedBytes = Math.max(0L, heap.getCommitted());
        long heapMaxBytes = heap.getMax();
        long nonHeapUsedBytes = Math.max(0L, nonHeap.getUsed());

        double heapUsedMb = heapUsedBytes / BYTES_PER_MB;
        double heapCommittedMb = heapCommittedBytes / BYTES_PER_MB;
        double heapMaxMb = heapMaxBytes > 0L ? (heapMaxBytes / BYTES_PER_MB) : -1.0;
        double heapOccupancyPct = heapMaxBytes > 0L ? ((heapUsedBytes * 100.0) / heapMaxBytes) : -1.0;
        double nonHeapUsedMb = nonHeapUsedBytes / BYTES_PER_MB;

        boolean softGcTriggered = memoryOptimizer.evaluate(heapUsedBytes, heapMaxBytes);

        long totalGcCount = 0L;
        long totalGcTimeMs = 0L;
        List<GarbageCollectorMXBean> gcBeans = ManagementFactory.getGarbageCollectorMXBeans();
        for (int i = 0; i < gcBeans.size(); i++) {
            GarbageCollectorMXBean gc = gcBeans.get(i);
            long count = gc.getCollectionCount();
            if (count > 0L) {
                totalGcCount += count;
            }
            long time = gc.getCollectionTime();
            if (time > 0L) {
                totalGcTimeMs += time;
            }
        }

        int liveThreads = threadBean.getThreadCount();
        int daemonThreads = threadBean.getDaemonThreadCount();

        double processCpuPct = readCpuPercent(processCpuLoadMethod);
        double systemCpuPct = readCpuPercent(systemCpuLoadMethod);

        StringBuilder sb = new StringBuilder(320);
        sb.append(TELEMETRY_PREFIX);
        sb.append('{');
        appendLongField(sb, "timestampMs", timestampMs, true);
        appendLongField(sb, "uptimeMs", uptimeMs, false);
        appendDoubleField(sb, "heapUsedMb", heapUsedMb, false);
        appendDoubleField(sb, "heapCommittedMb", heapCommittedMb, false);
        appendDoubleField(sb, "heapMaxMb", heapMaxMb, false);
        appendDoubleField(sb, "heapOccupancyPct", heapOccupancyPct, false);
        appendDoubleField(sb, "nonHeapMb", nonHeapUsedMb, false);
        appendLongField(sb, "gcCount", totalGcCount, false);
        appendLongField(sb, "gcTimeMs", totalGcTimeMs, false);
        appendLongField(sb, "liveThreads", liveThreads, false);
        appendLongField(sb, "daemonThreads", daemonThreads, false);
        appendDoubleField(sb, "processCpuPct", processCpuPct, false);
        appendDoubleField(sb, "systemCpuPct", systemCpuPct, false);
        appendBooleanField(sb, "softGcTriggered", softGcTriggered, false);
        appendLongField(sb, "softGcCount", memoryOptimizer.getSoftGcCount(), false);
        sb.append('}');

        System.out.println(sb.toString());
    }

    private double readCpuPercent(Method method) {
        if (method == null || osBean == null) {
            return -1.0;
        }
        try {
            Object result = method.invoke(osBean);
            if (result instanceof Double) {
                double val = ((Double) result).doubleValue();
                if (Double.isNaN(val) || Double.isInfinite(val) || val < 0.0) {
                    return -1.0;
                }
                double pct = val * 100.0;
                if (pct > 100.0) {
                    pct = 100.0;
                }
                return pct;
            }
        } catch (Throwable ignored) {
            // Fall through to -1.0
        }
        return -1.0;
    }

    private static void appendLongField(StringBuilder sb, String key, long value, boolean first) {
        if (!first) {
            sb.append(',');
        }
        sb.append('"').append(escapeJson(key)).append("\":").append(value);
    }

    private static void appendDoubleField(StringBuilder sb, String key, double value, boolean first) {
        if (!first) {
            sb.append(',');
        }
        sb.append('"').append(escapeJson(key)).append("\":");
        if (Double.isNaN(value) || Double.isInfinite(value)) {
            sb.append("-1.0");
        } else {
            sb.append(String.format(Locale.ROOT, "%.2f", value));
        }
    }

    private static void appendBooleanField(StringBuilder sb, String key, boolean value, boolean first) {
        if (!first) {
            sb.append(',');
        }
        sb.append('"').append(escapeJson(key)).append("\":").append(value ? "true" : "false");
    }

    static String escapeJson(String input) {
        if (input == null) {
            return "";
        }
        StringBuilder out = new StringBuilder(input.length());
        for (int i = 0; i < input.length(); i++) {
            char c = input.charAt(i);
            switch (c) {
                case '"':
                    out.append("\\\"");
                    break;
                case '\\':
                    out.append("\\\\");
                    break;
                case '\b':
                    out.append("\\b");
                    break;
                case '\f':
                    out.append("\\f");
                    break;
                case '\n':
                    out.append("\\n");
                    break;
                case '\r':
                    out.append("\\r");
                    break;
                case '\t':
                    out.append("\\t");
                    break;
                default:
                    if (c < 0x20) {
                        out.append(String.format(Locale.ROOT, "\\u%04x", (int) c));
                    } else {
                        out.append(c);
                    }
                    break;
            }
        }
        return out.toString();
    }
}
