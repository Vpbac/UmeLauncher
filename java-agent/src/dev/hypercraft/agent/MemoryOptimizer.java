package dev.hypercraft.agent;

import java.util.concurrent.atomic.AtomicLong;

/**
 * Safe runtime memory guard that monitors heap occupancy and triggers a soft GC
 * hint only when occupancy exceeds the configured threshold and the strict
 * cooldown window (>= 60 seconds) has elapsed.
 */
public final class MemoryOptimizer {

    public static final long MIN_COOLDOWN_MS = 60_000L;

    private final boolean enabled;
    private final double softGcThresholdPct;
    private final long cooldownMs;
    private final AtomicLong softGcCount = new AtomicLong(0L);
    private volatile long lastTriggerNanos = 0L;

    public MemoryOptimizer(boolean enabled, double softGcThresholdPct, long cooldownMs) {
        this.enabled = enabled;
        this.softGcThresholdPct = clampThreshold(softGcThresholdPct);
        this.cooldownMs = Math.max(MIN_COOLDOWN_MS, cooldownMs);
    }

    private static double clampThreshold(double value) {
        if (Double.isNaN(value) || Double.isInfinite(value)) {
            return 88.0;
        }
        if (value < 50.0) {
            return 50.0;
        }
        if (value > 99.0) {
            return 99.0;
        }
        return value;
    }

    /**
     * Evaluates current heap usage and triggers a soft cleanup hint if enabled,
     * above threshold, and outside the cooldown window.
     *
     * @param heapUsedBytes current heap used in bytes
     * @param heapMaxBytes  configured heap max in bytes
     * @return true if a soft GC hint was triggered during this evaluation
     */
    public boolean evaluate(long heapUsedBytes, long heapMaxBytes) {
        if (!enabled || heapMaxBytes <= 0L || heapUsedBytes <= 0L) {
            return false;
        }

        double occupancyPct = (heapUsedBytes * 100.0) / heapMaxBytes;
        if (occupancyPct < softGcThresholdPct) {
            return false;
        }

        long nowNanos = System.nanoTime();
        long prevNanos = lastTriggerNanos;
        if (prevNanos != 0L) {
            long elapsedMs = (nowNanos - prevNanos) / 1_000_000L;
            if (elapsedMs < cooldownMs) {
                return false;
            }
        }

        lastTriggerNanos = nowNanos;
        softGcCount.incrementAndGet();
        System.gc();
        return true;
    }

    public boolean isEnabled() {
        return enabled;
    }

    public double getSoftGcThresholdPct() {
        return softGcThresholdPct;
    }

    public long getCooldownMs() {
        return cooldownMs;
    }

    public long getSoftGcCount() {
        return softGcCount.get();
    }
}
