import { useEffect, useState } from "react";
import {
  Settings,
  Save,
  FolderOpen,
  Cpu,
  Zap,
  Download,
  Loader2,
  RotateCcw,
} from "lucide-react";
import type {
  GcProfile,
  JavaInstallation,
  LauncherSettings,
  SystemSpecs,
} from "../types/launcher";
import { api } from "../api/safeTauri";
import { extractErrorMessage, formatMb, getGcProfileMeta } from "../utils/format";
import { useToast } from "../components/ToastProvider";

interface SettingsPageProps {
  settings: LauncherSettings | null;
  systemSpecs: SystemSpecs | null;
  onSaveSettings: (next: LauncherSettings) => Promise<void>;
}

const GC_PROFILES: GcProfile[] = ["g1LowLatency", "shenandoah", "zgc", "aikar", "custom"];

export function SettingsPage({
  settings,
  systemSpecs,
  onSaveSettings,
}: SettingsPageProps) {
  const { notify } = useToast();
  const [draft, setDraft] = useState<LauncherSettings | null>(settings);
  const [javas, setJavas] = useState<JavaInstallation[]>([]);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    setDraft(settings);
  }, [settings]);

  useEffect(() => {
    api
      .detectJavaInstallations()
      .then(setJavas)
      .catch(() => {});
  }, []);

  if (!draft) {
    return (
      <div className="h-full flex items-center justify-center text-slate-400 gap-2 text-sm">
        <Loader2 className="w-4 h-4 animate-spin text-emerald-400" />
        Loading settings...
      </div>
    );
  }

  const maxSystemRam = Math.max(1024, Math.min(32768, systemSpecs?.totalMemoryMb ?? 16384));

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      await onSaveSettings(draft);
    } catch (err) {
      notify("Failed to save settings", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="h-full flex flex-col overflow-hidden">
      <header className="px-7 pt-6 pb-4 border-b border-hyper-border/70 flex items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold tracking-tight text-slate-100 flex items-center gap-2.5">
            <Settings className="w-6 h-6 text-cyan-400" />
            Launcher Settings
          </h1>
          <p className="text-xs text-slate-400 mt-1">
            Configure default memory, GC profile, directories, downloads, and OS-level FPS tweaks.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => settings && setDraft(settings)}
            className="hc-btn-secondary text-xs"
          >
            <RotateCcw className="w-3.5 h-3.5" />
            Reset
          </button>
          <button
            type="button"
            onClick={handleSave}
            disabled={saving}
            className="hc-btn-primary text-xs"
          >
            {saving ? <Loader2 className="w-4 h-4 animate-spin" /> : <Save className="w-4 h-4" />}
            Save Changes
          </button>
        </div>
      </header>

      <form onSubmit={handleSave} className="flex-1 overflow-y-auto px-7 py-6 space-y-6 max-w-4xl">
        {/* Directories & Java */}
        <section className="hc-card p-5 space-y-4">
          <h2 className="text-sm font-bold text-slate-100 flex items-center gap-2">
            <FolderOpen className="w-4 h-4 text-emerald-400" />
            Storage &amp; Java Runtime
          </h2>

          <div>
            <label className="block text-xs font-semibold text-slate-300 mb-1.5">
              Instances Directory
            </label>
            <div className="flex gap-2">
              <input
                type="text"
                value={draft.instancesDir}
                onChange={(e) => setDraft({ ...draft, instancesDir: e.target.value })}
                className="hc-input font-mono text-xs"
              />
              <button
                type="button"
                onClick={async () => {
                  const dir = await api.pickDirectory("Select Instances Directory");
                  if (dir) setDraft({ ...draft, instancesDir: dir });
                }}
                className="hc-btn-secondary shrink-0 text-xs"
              >
                Browse
              </button>
            </div>
          </div>

          <div>
            <label className="block text-xs font-semibold text-slate-300 mb-1.5">
              Default Java Path (leave empty for Auto-Detect per MC version)
            </label>
            <div className="flex gap-2">
              <input
                type="text"
                value={draft.javaPath ?? ""}
                onChange={(e) =>
                  setDraft({ ...draft, javaPath: e.target.value.trim() ? e.target.value : null })
                }
                placeholder="Auto-select Java 8 / 17 / 21 automatically"
                className="hc-input font-mono text-xs"
              />
              <button
                type="button"
                onClick={async () => {
                  const picked = await api.pickJavaExecutable();
                  if (picked) setDraft({ ...draft, javaPath: picked });
                }}
                className="hc-btn-secondary shrink-0 text-xs"
              >
                Browse
              </button>
            </div>
            {javas.length > 0 && (
              <div className="mt-2 flex items-center gap-1.5 flex-wrap">
                <span className="text-[11px] text-slate-500">Detected:</span>
                {javas.map((j) => (
                  <button
                    key={j.path}
                    type="button"
                    onClick={() => setDraft({ ...draft, javaPath: j.path })}
                    className="text-[11px] px-2 py-0.5 rounded bg-hyper-bg border border-hyper-border hover:border-emerald-500/50 text-slate-300 font-mono"
                  >
                    Java {j.majorVersion} ({j.vendor})
                  </button>
                ))}
              </div>
            )}
          </div>
        </section>

        {/* Default Memory & GC */}
        <section className="hc-card p-5 space-y-4">
          <h2 className="text-sm font-bold text-slate-100 flex items-center gap-2">
            <Cpu className="w-4 h-4 text-cyan-400" />
            Default Memory &amp; Garbage Collector
          </h2>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
            <div className="space-y-1.5">
              <div className="flex justify-between text-xs">
                <span className="text-slate-300 font-medium">Default Min RAM (-Xms)</span>
                <span className="font-mono text-cyan-300 font-bold">
                  {formatMb(draft.defaultMinMemoryMb)}
                </span>
              </div>
              <input
                type="range"
                min={512}
                max={draft.defaultMaxMemoryMb}
                step={256}
                value={Math.min(draft.defaultMinMemoryMb, draft.defaultMaxMemoryMb)}
                onChange={(e) =>
                  setDraft({ ...draft, defaultMinMemoryMb: Number(e.target.value) })
                }
                className="w-full hc-slider"
              />
            </div>

            <div className="space-y-1.5">
              <div className="flex justify-between text-xs">
                <span className="text-slate-300 font-medium">Default Max RAM (-Xmx)</span>
                <span className="font-mono text-emerald-400 font-bold">
                  {formatMb(draft.defaultMaxMemoryMb)}
                </span>
              </div>
              <input
                type="range"
                min={1024}
                max={maxSystemRam}
                step={512}
                value={draft.defaultMaxMemoryMb}
                onChange={(e) => {
                  const val = Number(e.target.value);
                  setDraft({
                    ...draft,
                    defaultMaxMemoryMb: val,
                    defaultMinMemoryMb: Math.min(draft.defaultMinMemoryMb, val),
                  });
                }}
                className="w-full hc-slider"
              />
              {draft.defaultMaxMemoryMb > (systemSpecs?.maxSafeMemoryMb ?? Infinity) && (
                <p className="text-[11px] text-amber-400 leading-snug">
                  Cao hơn mức an toàn hiện tại ({formatMb(systemSpecs?.maxSafeMemoryMb ?? 0)}).
                  Vẫn cho phép, nhưng dễ crash nếu máy đang thiếu RAM.
                </p>
              )}
            </div>
          </div>

          <div>
            <label className="block text-xs font-semibold text-slate-300 mb-1.5">
              Default GC Profile
            </label>
            <select
              value={draft.defaultGcProfile}
              onChange={(e) =>
                setDraft({ ...draft, defaultGcProfile: e.target.value as GcProfile })
              }
              className="hc-select"
            >
              {GC_PROFILES.map((p) => (
                <option key={p} value={p}>
                  {getGcProfileMeta(p).label} — {getGcProfileMeta(p).tagline}
                </option>
              ))}
            </select>
          </div>
        </section>

        {/* Downloads & Performance Toggles */}
        <section className="hc-card p-5 space-y-4">
          <h2 className="text-sm font-bold text-slate-100 flex items-center gap-2">
            <Zap className="w-4 h-4 text-amber-400" />
            Performance &amp; Downloads
          </h2>

          <div className="space-y-1.5">
            <div className="flex justify-between text-xs">
              <span className="text-slate-300 font-medium flex items-center gap-1.5">
                <Download className="w-3.5 h-3.5 text-cyan-400" />
                Concurrent Asset &amp; Mod Downloads
              </span>
              <span className="font-mono text-emerald-400 font-bold">
                {draft.concurrentDownloads} streams
              </span>
            </div>
            <input
              type="range"
              min={1}
              max={16}
              step={1}
              value={draft.concurrentDownloads}
              onChange={(e) =>
                setDraft({ ...draft, concurrentDownloads: Number(e.target.value) })
              }
              className="w-full hc-slider"
            />
          </div>

          <div className="space-y-2.5 pt-2">
            {[
              {
                key: "enableHypercraftAgent" as const,
                title: "Enable HyperCraft Java Agent by Default",
                desc: "Attach hypercraft-agent.jar for real-time Heap/GC/CPU telemetry and safe soft-GC guard.",
              },
              {
                key: "enableHighPriority" as const,
                title: "Elevate Minecraft Process to High Priority (Windows)",
                desc: "Uses Windows HIGH_PRIORITY_CLASS so background apps cause fewer frame drops.",
              },
              {
                key: "enableGamemodeTweaks" as const,
                title: "Pre-Launch OS & Cache Tweaks",
                desc: "Runs RAM headroom verification and cleans stale temp files before launch.",
              },
              {
                key: "closeLauncherOnLaunch" as const,
                title: "Minimize / Hide Launcher While Playing",
                desc: "Reduces WebView GPU/RAM overhead while Minecraft is active.",
              },
            ].map((item) => (
              <label
                key={item.key}
                className="flex items-center justify-between gap-4 p-3.5 rounded-xl bg-hyper-bg/70 border border-hyper-border cursor-pointer hover:border-slate-600 transition-colors"
              >
                <div>
                  <div className="text-xs font-semibold text-slate-100">{item.title}</div>
                  <div className="text-[11px] text-slate-400 mt-0.5">{item.desc}</div>
                </div>
                <input
                  type="checkbox"
                  checked={draft[item.key]}
                  onChange={(e) => setDraft({ ...draft, [item.key]: e.target.checked })}
                  className="w-4 h-4 rounded border-hyper-border bg-hyper-panel text-emerald-500 shrink-0"
                />
              </label>
            ))}
          </div>
        </section>

        {/* Discord Rich Presence */}
        <section className="glass-card p-5 space-y-4">
          <div className="flex items-center justify-between gap-3">
            <div>
              <h2 className="text-sm font-semibold text-white">Discord Rich Presence</h2>
              <p className="text-xs text-slate-400 mt-0.5">
                Hiển thị trạng thái đang dùng <span className="text-emerald-400">UmeLauncher</span> + logo app trên hồ sơ Discord của bạn.
              </p>
            </div>
            <label className="inline-flex items-center gap-2 cursor-pointer">
              <span className="text-xs text-slate-400">
                {draft.enableDiscordRpc !== false ? "On" : "Off"}
              </span>
              <input
                type="checkbox"
                checked={draft.enableDiscordRpc !== false}
                onChange={(e) =>
                  setDraft({ ...draft, enableDiscordRpc: e.target.checked })
                }
                className="w-4 h-4 rounded border-hyper-border bg-hyper-panel text-emerald-500"
              />
            </label>
          </div>

          <div className="space-y-2">
            <label className="text-xs font-medium text-slate-300 block">
              Discord Application ID (Client ID)
            </label>
            <input
              type="text"
              value={draft.discordClientId ?? ""}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  discordClientId: e.target.value.trim() || null,
                })
              }
              placeholder="Ví dụ: 1234567890123456789 (tạo app tên UmeLauncher tại discord.com/developers)"
              className="w-full px-3.5 py-2.5 rounded-xl bg-hyper-panel border border-hyper-border text-sm text-white placeholder-slate-500 focus:outline-none focus:border-emerald-500/60"
            />
            {draft.enableDiscordRpc !== false && !draft.discordClientId && (
              <p className="text-[11px] text-amber-400 leading-relaxed">
                Chưa có Client ID — Rich Presence sẽ không hoạt động. Hãy tạo Application tại
                discord.com/developers/applications rồi dán Application ID vào đây.
              </p>
            )}
            {draft.discordClientId && !/^\d{17,20}$/.test(draft.discordClientId) && (
              <p className="text-[11px] text-amber-400 leading-relaxed">
                Client ID không hợp lệ — Discord Application ID là một dãy 17–20 chữ số.
              </p>
            )}
            <p className="text-[11px] text-slate-500 leading-relaxed">
              Tạo 1 Application tên <strong className="text-slate-300">UmeLauncher</strong> tại{" "}
              <span className="text-cyan-400">discord.com/developers/applications</span> rồi dán{" "}
              <strong className="text-slate-300">Application ID</strong> vào đây — khi Discord đang
              chạy, logo UmeLauncher sẽ hiển thị trên hồ sơ của bạn.
            </p>
          </div>
        </section>

        {/* CurseForge API Integration */}
        <section className="glass-card p-5 space-y-3">
          <div>
            <h2 className="text-sm font-semibold text-white">CurseForge API Key (Tùy chọn)</h2>
            <p className="text-xs text-slate-400 mt-0.5">
              Dùng để duyệt &amp; tìm kiếm trực tiếp Mod / Modpack trên CurseForge và tăng tốc import gói CurseForge `.zip`.
            </p>
          </div>
          <div className="space-y-2">
            <input
              type="password"
              value={draft.curseforgeApiKey ?? ""}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  curseforgeApiKey: e.target.value.trim() || null,
                })
              }
              placeholder="Dán CurseForge Core API Key ($2a$10$...) tại đây"
              className="w-full px-3.5 py-2.5 rounded-xl bg-hyper-panel border border-hyper-border text-sm text-white placeholder-slate-500 focus:outline-none focus:border-amber-500/60"
            />
            <p className="text-[11px] text-slate-500 leading-relaxed">
              Lấy API key miễn phí tại{" "}
              <span className="text-amber-400">console.curseforge.com</span>. Nếu chưa có key, bạn
              vẫn có thể dán trực tiếp link CurseForge hoặc Project ID trong mục{" "}
              <strong className="text-slate-300">Discover → CurseForge</strong> để cài mod/modpack.
            </p>
          </div>
        </section>
      </form>
    </div>
  );
}
