import type { GcProfile, ModLoader, ModpackFormat } from "../types/launcher";

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(2)} MB`;
  return `${(mb / 1024).toFixed(2)} GB`;
}

export function formatMb(mb: number): string {
  if (mb >= 1024) {
    const gb = mb / 1024;
    return Number.isInteger(gb) ? `${gb} GB` : `${gb.toFixed(1)} GB`;
  }
  return `${Math.round(mb)} MB`;
}

export function formatDownloads(count: number): string {
  if (count >= 1_000_000) return `${(count / 1_000_000).toFixed(1)}M`;
  if (count >= 1_000) return `${(count / 1_000).toFixed(1)}K`;
  return String(count);
}

export function formatPlayTime(seconds: number): string {
  if (!seconds || seconds < 60) return "< 1m";
  const mins = Math.floor(seconds / 60);
  const hours = Math.floor(mins / 60);
  const remMins = mins % 60;
  if (hours === 0) return `${mins}m`;
  return `${hours}h ${remMins}m`;
}

export function formatDateShort(iso: string | null | undefined): string {
  if (!iso) return "Never";
  try {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleDateString(undefined, {
      month: "short",
      day: "numeric",
      year: "numeric",
    });
  } catch {
    return iso;
  }
}

export function getLoaderMeta(loader: ModLoader): {
  label: string;
  badgeClass: string;
  dotClass: string;
} {
  switch (loader) {
    case "fabric":
      return {
        label: "Fabric",
        badgeClass: "bg-amber-500/15 text-amber-300 border border-amber-500/30",
        dotClass: "bg-amber-400",
      };
    case "forge":
      return {
        label: "Forge",
        badgeClass: "bg-orange-500/15 text-orange-300 border border-orange-500/30",
        dotClass: "bg-orange-400",
      };
    case "neoforge":
      return {
        label: "NeoForge",
        badgeClass: "bg-rose-500/15 text-rose-300 border border-rose-500/30",
        dotClass: "bg-rose-400",
      };
    case "quilt":
      return {
        label: "Quilt",
        badgeClass: "bg-purple-500/15 text-purple-300 border border-purple-500/30",
        dotClass: "bg-purple-400",
      };
    case "vanilla":
    default:
      return {
        label: "Vanilla",
        badgeClass: "bg-emerald-500/15 text-emerald-300 border border-emerald-500/30",
        dotClass: "bg-emerald-400",
      };
  }
}

export function getGcProfileMeta(profile: GcProfile): {
  label: string;
  shortLabel: string;
  tagline: string;
  badgeClass: string;
} {
  switch (profile) {
    case "g1LowLatency":
      return {
        label: "G1 Client Tuned (Recommended — Low Stutter)",
        shortLabel: "G1-Client",
        tagline: "Benchmarked client G1GC + C2 JIT tuning — best frame pacing on Java 17 & 21+",
        badgeClass: "bg-emerald-500/15 text-emerald-300 border border-emerald-500/30",
      };
    case "shenandoah":
      return {
        label: "Shenandoah Low-Stutter (Java 17+)",
        shortLabel: "Shenandoah",
        tagline: "Concurrent IU collector with ultra-low pause times for smooth 1% low FPS",
        badgeClass: "bg-amber-500/15 text-amber-300 border border-amber-500/30",
      };
    case "zgc":
      return {
        label: "Generational ZGC (Java 21+ / 12GB+)",
        shortLabel: "Gen-ZGC",
        tagline: "Sub-millisecond concurrent GC — ideal for Java 21+ with 12 GB+ RAM",
        badgeClass: "bg-cyan-500/15 text-cyan-300 border border-cyan-500/30",
      };
    case "aikar":
      return {
        label: "Aikar's Flags (Legacy / Server-style)",
        shortLabel: "Aikar",
        tagline: "Classic server-oriented G1GC preset — kept for legacy compatibility",
        badgeClass: "bg-purple-500/15 text-purple-300 border border-purple-500/30",
      };
    case "custom":
    default:
      return {
        label: "Custom Flags",
        shortLabel: "Custom",
        tagline: "Manual JVM arguments only — full expert control",
        badgeClass: "bg-slate-500/20 text-slate-300 border border-slate-500/30",
      };
  }
}

export function getModpackFormatLabel(format: ModpackFormat): string {
  switch (format) {
    case "modrinth":
      return "Modrinth (.mrpack)";
    case "curseforge":
      return "CurseForge (.zip)";
    case "sklauncher":
      return "SKlauncher (.zip)";
    case "multimc":
      return "MultiMC / Prism (.zip)";
    default:
      return "Unknown Archive";
  }
}

const AVATAR_GRADIENTS = [
  "from-emerald-500 to-cyan-500",
  "from-cyan-500 to-blue-500",
  "from-purple-500 to-pink-500",
  "from-amber-500 to-orange-500",
  "from-teal-500 to-emerald-500",
  "from-indigo-500 to-purple-500",
];

export function getAvatarStyle(username: string): {
  gradient: string;
  initials: string;
  skinType: "Steve" | "Alex";
} {
  let hash = 0;
  for (let i = 0; i < username.length; i++) {
    hash = (hash * 31 + username.charCodeAt(i)) | 0;
  }
  const idx = Math.abs(hash) % AVATAR_GRADIENTS.length;
  const initials = username.slice(0, 2).toUpperCase() || "HC";
  const skinType = Math.abs(hash) % 2 === 0 ? "Steve" : "Alex";
  return {
    gradient: AVATAR_GRADIENTS[idx],
    initials,
    skinType,
  };
}

export function extractErrorMessage(err: unknown): string {
  if (typeof err === "string") return err;
  if (err && typeof err === "object" && "message" in err) {
    return String((err as { message: unknown }).message);
  }
  return "An unexpected error occurred";
}
