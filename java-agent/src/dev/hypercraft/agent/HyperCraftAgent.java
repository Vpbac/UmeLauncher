package dev.hypercraft.agent;

import java.lang.instrument.Instrumentation;
import java.util.Locale;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * HyperCraft Launcher Java Performance & Telemetry Agent.
 * Attach via {@code -javaagent:hypercraft-agent.jar=intervalMs=2000,softGcThreshold=88,enableSoftGc=true,quiet=false}.
 */
public final class HyperCraftAgent {

    public static final long DEFAULT_INTERVAL_MS = 2000L;
    public static final double DEFAULT_SOFT_GC_THRESHOLD = 88.0;
    public static final boolean DEFAULT_ENABLE_SOFT_GC = true;
    public static final boolean DEFAULT_QUIET = false;
    public static final long DEFAULT_SOFT_GC_COOLDOWN_MS = MemoryOptimizer.MIN_COOLDOWN_MS;

    private static final AtomicBoolean STARTED = new AtomicBoolean(false);

    private HyperCraftAgent() {
    }

    public static void premain(String agentArgs, Instrumentation inst) {
        startAgent(agentArgs);
    }

    public static void agentmain(String agentArgs, Instrumentation inst) {
        startAgent(agentArgs);
    }

    private static void startAgent(String agentArgs) {
        if (!STARTED.compareAndSet(false, true)) {
            return;
        }

        try {
            AgentConfig config = parseArgs(agentArgs);
            MemoryOptimizer optimizer = new MemoryOptimizer(
                    config.enableSoftGc,
                    config.softGcThreshold,
                    config.softGcCooldownMs
            );
            final TelemetryReporter reporter = new TelemetryReporter(config.intervalMs, optimizer);
            reporter.start();

            Runtime.getRuntime().addShutdownHook(new Thread(new Runnable() {
                @Override
                public void run() {
                    reporter.stop();
                }
            }, "HyperCraft-Telemetry-Shutdown"));

            if (!config.quiet) {
                System.out.println(String.format(
                        Locale.ROOT,
                        "[HYPERCRAFT_AGENT] Active (intervalMs=%d, softGcThreshold=%.0f%%, enableSoftGc=%s, cooldownMs=%d)",
                        config.intervalMs,
                        optimizer.getSoftGcThresholdPct(),
                        optimizer.isEnabled(),
                        optimizer.getCooldownMs()
                ));
            }
        } catch (Throwable t) {
            // Never prevent the host Minecraft JVM from starting
            System.err.println("[HYPERCRAFT_AGENT] Failed to initialize: " + t.getMessage());
        }
    }

    static AgentConfig parseArgs(String agentArgs) {
        long intervalMs = DEFAULT_INTERVAL_MS;
        double softGcThreshold = DEFAULT_SOFT_GC_THRESHOLD;
        boolean enableSoftGc = DEFAULT_ENABLE_SOFT_GC;
        boolean quiet = DEFAULT_QUIET;
        long softGcCooldownMs = DEFAULT_SOFT_GC_COOLDOWN_MS;

        if (agentArgs != null && !agentArgs.trim().isEmpty()) {
            String[] pairs = agentArgs.split("[,;]");
            for (int i = 0; i < pairs.length; i++) {
                String token = pairs[i].trim();
                if (token.isEmpty()) {
                    continue;
                }
                int eqIdx = token.indexOf('=');
                if (eqIdx <= 0 || eqIdx == token.length() - 1) {
                    continue;
                }
                String key = token.substring(0, eqIdx).trim();
                String value = token.substring(eqIdx + 1).trim();

                if ("intervalMs".equalsIgnoreCase(key)) {
                    intervalMs = parseLong(value, intervalMs);
                } else if ("softGcThreshold".equalsIgnoreCase(key)) {
                    softGcThreshold = parseDouble(value, softGcThreshold);
                } else if ("enableSoftGc".equalsIgnoreCase(key)) {
                    enableSoftGc = parseBoolean(value, enableSoftGc);
                } else if ("quiet".equalsIgnoreCase(key)) {
                    quiet = parseBoolean(value, quiet);
                } else if ("softGcCooldownMs".equalsIgnoreCase(key)) {
                    softGcCooldownMs = parseLong(value, softGcCooldownMs);
                }
            }
        }

        if (intervalMs < 100L) {
            intervalMs = 100L;
        }
        if (softGcCooldownMs < MemoryOptimizer.MIN_COOLDOWN_MS) {
            softGcCooldownMs = MemoryOptimizer.MIN_COOLDOWN_MS;
        }

        return new AgentConfig(intervalMs, softGcThreshold, enableSoftGc, quiet, softGcCooldownMs);
    }

    private static long parseLong(String value, long fallback) {
        try {
            return Long.parseLong(value);
        } catch (NumberFormatException e) {
            return fallback;
        }
    }

    private static double parseDouble(String value, double fallback) {
        try {
            double parsed = Double.parseDouble(value);
            return (Double.isNaN(parsed) || Double.isInfinite(parsed)) ? fallback : parsed;
        } catch (NumberFormatException e) {
            return fallback;
        }
    }

    private static boolean parseBoolean(String value, boolean fallback) {
        if ("true".equalsIgnoreCase(value) || "1".equals(value) || "yes".equalsIgnoreCase(value)) {
            return true;
        }
        if ("false".equalsIgnoreCase(value) || "0".equals(value) || "no".equals(value)) {
            return false;
        }
        return fallback;
    }

    static final class AgentConfig {
        final long intervalMs;
        final double softGcThreshold;
        final boolean enableSoftGc;
        final boolean quiet;
        final long softGcCooldownMs;

        AgentConfig(long intervalMs, double softGcThreshold, boolean enableSoftGc, boolean quiet, long softGcCooldownMs) {
            this.intervalMs = intervalMs;
            this.softGcThreshold = softGcThreshold;
            this.enableSoftGc = enableSoftGc;
            this.quiet = quiet;
            this.softGcCooldownMs = softGcCooldownMs;
        }
    }
}
