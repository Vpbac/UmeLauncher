import { useEffect, useState } from "react";
import {
  Shirt,
  Search,
  Upload,
  Globe,
  RotateCw,
  Check,
  Loader2,
  RotateCcw,
  Sparkles,
  User,
  Flag,
  Trash2,
} from "lucide-react";
import type { Account, LauncherSettings } from "../types/launcher";
import { api } from "../api/safeTauri";
import { extractErrorMessage } from "../utils/format";
import { useToast } from "../components/ToastProvider";
import { SkinPreview } from "../components/SkinPreview";
import { useI18n } from "../i18n";

interface SkinsPageProps {
  accounts: Account[];
  selectedAccountId: string | null;
  onSelectAccount: (accountId: string) => void;
  skinCache: Record<string, string | null>;
  onSkinLoaded: (accountId: string, dataUrl: string | null) => void;
  onAccountUpdated: (account: Account) => void;
  settings: LauncherSettings | null;
  onSaveSettings: (next: LauncherSettings) => Promise<void>;
  onGoAccounts: () => void;
}

type SkinSubTab = "username" | "upload" | "cape" | "sync";

const PLATFORM_PILLS: { id: string; label: string }[] = [
  { id: "auto", label: "Auto" },
  { id: "mojang", label: "Mojang" },
  { id: "elyby", label: "Ely.by" },
  { id: "littleskin", label: "LittleSkin" },
  { id: "tlauncher", label: "TLauncher" },
  { id: "xyrios", label: "Xyrios" },
];

const LOOKUP_EXAMPLES: { label: string; query: string; platform: string }[] = [
  { label: "Notch · Mojang", query: "Notch", platform: "mojang" },
  { label: "Nemu_chill · Ely.by", query: "Nemu_chill", platform: "elyby" },
  { label: "Steve · LittleSkin", query: "Steve", platform: "littleskin" },
  { label: "Notch · TLauncher", query: "Notch", platform: "tlauncher" },
  { label: "Notch · Xyrios", query: "Notch", platform: "xyrios" },
  {
    label: "Ely.by URL · Ellen Joe",
    query: "https://ely.by/skins/s3327603",
    platform: "auto",
  },
];

const SYNC_PROVIDERS: { id: string; label: string; desc: string }[] = [
  { id: "mojang", label: "Mojang", desc: "Official Minecraft player skins" },
  { id: "elyby", label: "Ely.by", desc: "Ely.by community skin database" },
  { id: "littleskin", label: "LittleSkin", desc: "Global Blessing Skin database" },
  { id: "tlauncher", label: "TLauncher", desc: "TLauncher skin catalog" },
];

function formatSourceBadge(source: string | null | undefined): string {
  switch ((source ?? "").toLowerCase()) {
    case "mojang":
      return "Mojang";
    case "elyby":
      return "Ely.by";
    case "littleskin":
      return "LittleSkin";
    case "tlauncher":
      return "TLauncher";
    case "xyrios":
    case "sklauncher":
      return "Xyrios";
    case "url":
      return "Direct PNG";
    case "local":
      return "Local PNG";
    default:
      return source || "Default";
  }
}

export function SkinsPage({
  accounts,
  selectedAccountId,
  onSelectAccount,
  skinCache,
  onSkinLoaded,
  onAccountUpdated,
  settings,
  onSaveSettings,
  onGoAccounts,
}: SkinsPageProps) {
  const { notify } = useToast();
  const { t } = useI18n();

  const account =
    accounts.find((a) => a.id === selectedAccountId) ?? accounts[0] ?? null;

  // Stage controls
  const [facing, setFacing] = useState<"front" | "back">("front");
  const [model, setModel] = useState<"classic" | "slim">("classic");
  const [subTab, setSubTab] = useState<SkinSubTab>("username");

  // Preview / Staged skin state
  const [stageDataUrl, setStageDataUrl] = useState<string | null>(null);
  const [stagedPath, setStagedPath] = useState<string | null>(null);
  const [stagedSource, setStagedSource] = useState<string | null>(null);
  const [stagedOverride, setStagedOverride] = useState<string | null>(null);
  const [dirty, setDirty] = useState(false);

  // Lookup form state
  const [searchInput, setSearchInput] = useState("");
  const [platform, setPlatform] = useState<string>("auto");
  const [finding, setFinding] = useState(false);
  const [applying, setApplying] = useState(false);

  // Sync settings state
  const [savingSync, setSavingSync] = useState(false);

  // Cape state
  const [stagedCapePath, setStagedCapePath] = useState<string | null>(null);
  const [capeDataUrl, setCapeDataUrl] = useState<string | null>(null);
  const [savingCape, setSavingCape] = useState(false);

  // Load the saved cape texture of the selected account onto the cape stage.
  useEffect(() => {
    if (!account || !account.capePath) {
      setStagedCapePath(account?.capePath ?? null);
      setCapeDataUrl(null);
      return;
    }
    setStagedCapePath(account.capePath);
    let cancelled = false;
    api
      .getCapeDataUrl(account.capePath)
      .then((url) => {
        if (!cancelled) setCapeDataUrl(url);
      })
      .catch(() => {
        if (!cancelled) setCapeDataUrl(null);
      });
    return () => {
      cancelled = true;
    };
  }, [account?.id, account?.capePath]);

  // Load selected account's saved local skin onto the stage
  useEffect(() => {
    if (!account) return;
    setModel((account.skinModel ?? "classic").toLowerCase() === "slim" ? "slim" : "classic");
    setStagedPath(account.skinPath ?? null);
    setStagedSource(account.skinSource ?? null);
    setStagedOverride(account.skinUsernameOverride ?? null);
    setSearchInput(account.skinUsernameOverride ?? "");
    setDirty(false);

    if (!account.skinPath) {
      setStageDataUrl(null);
      return;
    }

    if (skinCache[account.id] !== undefined) {
      setStageDataUrl(skinCache[account.id]);
      return;
    }

    let cancelled = false;
    api
      .getLocalSkinDataUrl(account.skinPath)
      .then((url) => {
        if (cancelled) return;
        setStageDataUrl(url);
        onSkinLoaded(account.id, url);
      })
      .catch(() => {
        if (!cancelled) setStageDataUrl(null);
      });
    return () => {
      cancelled = true;
    };
  }, [account?.id, account?.skinPath]);

  const runLookup = async (query: string, provider: string) => {
    if (!account) return;
    setFinding(true);
    try {
      const res = await api.resolvePlayerSkin(query, provider);
      if (res.found && res.skinDataUrl) {
        setStageDataUrl(res.skinDataUrl);
        setStagedPath(res.savedPath);
        setStagedSource(res.source ?? provider);
        setStagedOverride(query);
        if (res.model === "slim" || res.model === "classic") {
          setModel(res.model);
        }
        setDirty(true);
        notify(`Found skin on ${formatSourceBadge(res.source)}`, {
          description: "Click Apply Skin to save and sync in-game.",
          variant: "success",
        });
      } else {
        const isAuto = provider === "auto";
        const isUrl = /^https?:\/\//i.test(query);
        const looksLikeTitle = !isUrl && /\s/.test(query);
        const platformLabel = isAuto ? "all enabled databases" : formatSourceBadge(provider);
        let description: string;
        if (isUrl) {
          description =
            "Could not download a skin from that URL. Use an Ely.by skin page link (https://ely.by/skins/s...), a Xyrios link, or a direct .png link.";
        } else if (looksLikeTitle) {
          description = `"${query}" contains spaces, so it is a skin title, not a Minecraft username. Open that skin on Ely.by, copy the page URL (https://ely.by/skins/s...), then paste it here.`;
        } else if (isAuto) {
          description = `Checked ${platformLabel}. Offline account names are not registered on any database — that is normal, not a connection error. Your local PNG still works in-game. Try a sample player below to verify the databases.`;
        } else {
          description = `${platformLabel} responded normally but has no player named "${query}". These databases only list registered players.`;
        }
        notify(`No skin found for "${query}"`, {
          description,
          variant: "warning",
        });
      }
    } catch (err) {
      notify("Skin lookup failed", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setFinding(false);
    }
  };

  const handleFindSkin = async (e?: React.FormEvent) => {
    if (e) e.preventDefault();
    if (!account) return;
    const query = searchInput.trim() || account.username;
    await runLookup(query, platform);
  };

  const handleChoosePng = async () => {
    try {
      const picked = await api.pickSkinPngFile();
      if (!picked) return;
      const dataUrl = await api.getLocalSkinDataUrl(picked);
      if (!dataUrl) {
        notify("Invalid PNG file", {
          description: "Please select a valid 64×64 or 64×32 Minecraft skin PNG.",
          variant: "error",
        });
        return;
      }
      setStageDataUrl(dataUrl);
      setStagedPath(picked);
      setStagedSource("local");
      setStagedOverride(null);
      setDirty(true);
    } catch (err) {
      notify("Failed to load PNG", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    }
  };

  const handleApplySkin = async () => {
    if (!account) return;
    setApplying(true);
    try {
      const updated = await api.setAccountSkin(
        account.id,
        stagedPath,
        model,
        stagedSource,
        stagedOverride
      );
      onAccountUpdated(updated);
      const refreshedUrl = updated.skinPath
        ? await api.getLocalSkinDataUrl(updated.skinPath).catch(() => stageDataUrl)
        : null;
      setStageDataUrl(refreshedUrl);
      onSkinLoaded(updated.id, refreshedUrl);
      setDirty(false);
      notify(`Applied skin to ${updated.username}`, {
        description: `Model: ${model === "slim" ? "Slim (Alex)" : "Classic (Steve)"} • Ready in-game`,
        variant: "success",
      });
    } catch (err) {
      notify("Failed to apply skin", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setApplying(false);
    }
  };

  const handleResetDefault = async () => {
    if (!account) return;
    setApplying(true);
    try {
      const updated = await api.setAccountSkin(account.id, null, model, null, null);
      onAccountUpdated(updated);
      setStageDataUrl(null);
      setStagedPath(null);
      setStagedSource(null);
      setStagedOverride(null);
      setSearchInput("");
      onSkinLoaded(updated.id, null);
      setDirty(false);
      notify(`Reset ${updated.username} to default skin`, { variant: "info" });
    } catch (err) {
      notify("Failed to reset skin", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setApplying(false);
    }
  };

  const handleChooseCape = async () => {
    try {
      const picked = await api.pickCapePngFile();
      if (!picked) return;
      const dataUrl = await api.getCapeDataUrl(picked);
      if (!dataUrl) {
        notify("Invalid cape PNG file", {
          description: "Please select a valid 64×32 cape texture PNG.",
          variant: "error",
        });
        return;
      }
      setStagedCapePath(picked);
      setCapeDataUrl(dataUrl);
    } catch (err) {
      notify("Failed to load cape PNG", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    }
  };

  const handleApplyCape = async () => {
    if (!account || !stagedCapePath) return;
    setSavingCape(true);
    try {
      const updated = await api.setAccountCape(account.id, stagedCapePath);
      onAccountUpdated(updated);
      const url = updated.capePath
        ? await api.getCapeDataUrl(updated.capePath).catch(() => capeDataUrl)
        : null;
      setCapeDataUrl(url);
      setStagedCapePath(updated.capePath ?? null);
      notify(`Applied cape to ${updated.username}`, {
        description: "It will be copied to CustomSkinLoader/LocalSkin/capes at launch.",
        variant: "success",
      });
    } catch (err) {
      notify("Failed to apply cape", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setSavingCape(false);
    }
  };

  const handleRemoveCape = async () => {
    if (!account) return;
    setSavingCape(true);
    try {
      const updated = await api.setAccountCape(account.id, null);
      onAccountUpdated(updated);
      setStagedCapePath(null);
      setCapeDataUrl(null);
      notify(`Removed cape from ${updated.username}`, { variant: "info" });
    } catch (err) {
      notify("Failed to remove cape", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setSavingCape(false);
    }
  };

  const handleToggleSync = async (enabled: boolean) => {
    if (!settings) return;
    setSavingSync(true);
    try {
      await onSaveSettings({ ...settings, enableMultiPlatformSkins: enabled });
    } finally {
      setSavingSync(false);
    }
  };

  const handleToggleProvider = async (providerId: string) => {
    if (!settings) return;
    const current =
      settings.skinProviders && settings.skinProviders.length > 0
        ? settings.skinProviders
        : SYNC_PROVIDERS.map((p) => p.id);
    const exists = current.includes(providerId);
    const next = exists ? current.filter((x) => x !== providerId) : [...current, providerId];
    setSavingSync(true);
    try {
      await onSaveSettings({ ...settings, skinProviders: next });
    } finally {
      setSavingSync(false);
    }
  };

  if (!account) {
    return (
      <div className="h-full flex items-center justify-center p-8">
        <div className="hc-card p-10 text-center max-w-md">
          <Shirt className="w-10 h-10 text-emerald-400 mx-auto mb-3" />
          <h2 className="text-lg font-bold text-slate-100">No Offline Profile Yet</h2>
          <p className="text-xs text-slate-400 mt-1.5">
            Create an offline profile first to customize and preview your Minecraft skin.
          </p>
          <button onClick={onGoAccounts} className="hc-btn-primary mt-5">
            <User className="w-4 h-4" />
            Go to Accounts
          </button>
        </div>
      </div>
    );
  }

  const activeSyncProviders =
    settings?.skinProviders && settings.skinProviders.length > 0
      ? settings.skinProviders
      : SYNC_PROVIDERS.map((p) => p.id);

  return (
    <div className="h-full flex flex-col overflow-hidden">
      {/* Header */}
      <header className="px-7 pt-6 pb-4 border-b border-hyper-border/70 flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold tracking-tight text-slate-100 flex items-center gap-2.5">
            <Shirt className="w-6 h-6 text-emerald-400" />
            {t("skins.title")}
          </h1>
          <p className="text-xs text-slate-400 mt-1">{t("skins.subtitle")}</p>
        </div>

        {/* Account Selector Pill */}
        <div className="flex items-center gap-2.5">
          <span className="text-xs text-slate-400">{t("skins.profile")}:</span>
          <select
            value={account.id}
            onChange={(e) => onSelectAccount(e.target.value)}
            className="hc-select py-1.5 px-3 w-48 text-xs font-semibold"
          >
            {accounts.map((acc) => (
              <option key={acc.id} value={acc.id}>
                {acc.username}
              </option>
            ))}
          </select>
        </div>
      </header>

      {/* SKlauncher-Inspired 2-Column Workspace */}
      <div className="flex-1 overflow-y-auto px-7 py-6">
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 max-w-6xl mx-auto h-full min-h-[520px]">
          {/* LEFT COLUMN: Character Stage */}
          <section className="lg:col-span-5 hc-card p-6 flex flex-col justify-between items-center relative overflow-hidden">
            {/* Subtle radial spotlight */}
            <div
              className="pointer-events-none absolute inset-0"
              style={{
                background:
                  "radial-gradient(circle at 50% 44%, rgba(16,185,129,0.14) 0%, rgba(6,182,212,0.06) 38%, transparent 72%)",
              }}
            />

            {/* Top bar: Player Name + Source Badge */}
            <div className="w-full flex items-center justify-between gap-2 relative z-10">
              <div className="flex items-center gap-2 min-w-0">
                <span className="text-sm font-bold text-slate-100 truncate">
                  {account.username}
                </span>
                {dirty && (
                  <span className="hc-badge bg-amber-500/15 text-amber-300 border border-amber-500/30">
                    Preview
                  </span>
                )}
              </div>
              <span className="hc-badge bg-hyper-bg/90 border border-hyper-border text-cyan-300">
                {formatSourceBadge(stagedSource ?? account.skinSource)}
              </span>
            </div>

            {/* Character Render */}
            <div className="flex-1 flex flex-col items-center justify-center py-6 relative z-10">
              <SkinPreview
                username={account.username}
                skinDataUrl={stageDataUrl}
                model={model}
                variant="body"
                facing={facing}
                size={224}
              />
              {/* Soft floor shadow */}
              <div className="w-28 h-3 rounded-full bg-black/45 blur-md mt-3" />
            </div>

            {/* Floating Pill Controls: Front/Back + Classic/Slim */}
            <div className="w-full flex items-center justify-center gap-2.5 flex-wrap relative z-10">
              <button
                type="button"
                onClick={() => setFacing((f) => (f === "front" ? "back" : "front"))}
                className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-full bg-hyper-bg/90 border border-hyper-border hover:border-cyan-400/50 text-xs font-semibold text-slate-200 transition-all"
              >
                <RotateCw className="w-3.5 h-3.5 text-cyan-400" />
                {facing === "front" ? "Front View" : "Back View"}
              </button>

              <div className="inline-flex p-1 rounded-full bg-hyper-bg/90 border border-hyper-border">
                <button
                  type="button"
                  onClick={() => {
                    setModel("classic");
                    setDirty(true);
                  }}
                  className={`px-3 py-1 rounded-full text-xs font-semibold transition-all ${
                    model === "classic"
                      ? "bg-hyper-accent text-slate-950 shadow"
                      : "text-slate-400 hover:text-slate-100"
                  }`}
                >
                  Classic (Steve)
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setModel("slim");
                    setDirty(true);
                  }}
                  className={`px-3 py-1 rounded-full text-xs font-semibold transition-all ${
                    model === "slim"
                      ? "bg-hyper-accent text-slate-950 shadow"
                      : "text-slate-400 hover:text-slate-100"
                  }`}
                >
                  Slim (Alex)
                </button>
              </div>
            </div>
          </section>

          {/* RIGHT COLUMN: 3 Clean Tabs */}
          <section className="lg:col-span-7 hc-card p-6 flex flex-col justify-between gap-6">
            <div className="space-y-6">
              {/* Segmented Tab Switcher */}
              <div className="grid grid-cols-4 gap-1.5 p-1 rounded-xl bg-hyper-bg border border-hyper-border">
                {[
                  { id: "username" as const, label: t("skins.tabUsername"), icon: Search },
                  { id: "upload" as const, label: t("skins.tabUpload"), icon: Upload },
                  { id: "cape" as const, label: t("skins.tabCape"), icon: Flag },
                  { id: "sync" as const, label: t("skins.tabSync"), icon: Globe },
                ].map((tab) => {
                  const Icon = tab.icon;
                  const active = subTab === tab.id;
                  return (
                    <button
                      key={tab.id}
                      type="button"
                      onClick={() => setSubTab(tab.id)}
                      className={`flex items-center justify-center gap-2 py-2 px-3 rounded-lg text-xs font-semibold transition-all ${
                        active
                          ? "bg-hyper-panel text-emerald-300 border border-hyper-accent/40 shadow"
                          : "text-slate-400 hover:text-slate-100 border border-transparent"
                      }`}
                    >
                      <Icon className="w-3.5 h-3.5" />
                      {tab.label}
                    </button>
                  );
                })}
              </div>

              {/* TAB 1: BY USERNAME */}
              {subTab === "username" && (
                <div className="space-y-5">
                  <div>
                    <h2 className="text-base font-bold text-slate-100">
                      Find Skin by Username or URL
                    </h2>
                    <p className="text-xs text-slate-400 mt-1">
                      Look up any Minecraft player across Mojang, Ely.by, LittleSkin, TLauncher, or
                      paste an Ely.by skin page link, Xyrios link, or direct .png URL.
                    </p>
                  </div>

                  <form onSubmit={handleFindSkin} className="flex gap-2.5">
                    <div className="relative flex-1">
                      <Search className="w-4 h-4 text-slate-500 absolute left-3 top-2.5" />
                      <input
                        type="text"
                        value={searchInput}
                        onChange={(e) => setSearchInput(e.target.value)}
                        placeholder="Username, Ely.by skin URL, Xyrios link, or .png URL..."
                        className="hc-input pl-9"
                      />
                    </div>
                    <button
                      type="submit"
                      disabled={finding}
                      className="hc-btn-secondary px-4 shrink-0 hover:border-cyan-400/50"
                    >
                      {finding ? (
                        <>
                          <Loader2 className="w-4 h-4 animate-spin text-cyan-400" />
                          Finding...
                        </>
                      ) : (
                        <>
                          <Sparkles className="w-4 h-4 text-cyan-400" />
                          Find Skin
                        </>
                      )}
                    </button>
                  </form>

                  {/* Compact Platform Pills */}
                  <div className="space-y-2">
                    <div className="text-xs font-semibold text-slate-300">Platform Source</div>
                    <div className="flex items-center gap-2 flex-wrap">
                      {PLATFORM_PILLS.map((pill) => {
                        const selected = platform === pill.id;
                        return (
                          <button
                            key={pill.id}
                            type="button"
                            onClick={() => setPlatform(pill.id)}
                            className={`px-3 py-1.5 rounded-full text-xs font-semibold border transition-all ${
                              selected
                                ? "bg-emerald-500/15 text-emerald-300 border-emerald-500/50"
                                : "bg-hyper-bg text-slate-400 border-hyper-border hover:text-slate-200 hover:border-slate-600"
                            }`}
                          >
                            {pill.label}
                          </button>
                        );
                      })}
                    </div>
                  </div>

                  {/* Live lookup examples: proves the databases are reachable */}
                  <div className="rounded-xl border border-hyper-border bg-hyper-bg/40 p-3 space-y-2.5">
                    <div className="flex items-center gap-2 text-xs font-semibold text-slate-300">
                      <Globe className="w-3.5 h-3.5 text-emerald-400" />
                      Test a database or an Ely.by skin link
                    </div>
                    <div className="flex items-center gap-2 flex-wrap">
                      {LOOKUP_EXAMPLES.map((example) => (
                        <button
                          key={example.label}
                          type="button"
                          disabled={finding}
                          onClick={() => {
                            setSearchInput(example.query);
                            setPlatform(example.platform);
                            void runLookup(example.query, example.platform);
                          }}
                          className="px-2.5 py-1 rounded-lg text-[11px] font-medium border border-hyper-border bg-hyper-bg text-slate-400 hover:text-emerald-300 hover:border-emerald-500/50 disabled:opacity-50 transition-all"
                        >
                          {example.label}
                        </button>
                      ))}
                    </div>
                    <p className="text-[11px] leading-relaxed text-slate-500">
                      Databases only return skins for players registered there. Offline names like{" "}
                      <span className="text-slate-300">{account?.username ?? "your account"}</span>{" "}
                      are local-only — use{" "}
                      <span className="text-slate-300">Upload PNG</span> to set your own skin. Skin
                      titles with spaces (e.g. &quot;Shirakami Fubuki&quot;) are not usernames: open
                      the skin on Ely.by, copy its page link (
                      <span className="text-slate-300">https://ely.by/skins/s...</span>), then paste
                      it into the search box above.
                    </p>
                  </div>
                </div>
              )}

              {/* TAB 2: UPLOAD PNG */}
              {subTab === "upload" && (
                <div className="space-y-5">
                  <div>
                    <h2 className="text-base font-bold text-slate-100">Upload Local Skin File</h2>
                    <p className="text-xs text-slate-400 mt-1">
                      Choose any 64×64 or 64×32 Minecraft skin PNG from your PC. UmeLauncher copies
                      it cleanly and syncs it in-game automatically.
                    </p>
                  </div>

                  <button
                    type="button"
                    onClick={handleChoosePng}
                    className="w-full py-10 px-6 rounded-2xl border-2 border-dashed border-hyper-border hover:border-emerald-400/60 bg-hyper-bg/60 hover:bg-hyper-bg transition-all flex flex-col items-center justify-center gap-3 group"
                  >
                    <div className="w-12 h-12 rounded-2xl bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-400 group-hover:scale-105 transition-transform">
                      <Upload className="w-6 h-6" />
                    </div>
                    <div className="text-center">
                      <div className="text-sm font-bold text-slate-100">
                        Select 64×64 or 64×32 Minecraft Skin .PNG
                      </div>
                      <div className="text-xs text-slate-400 mt-1">
                        Click to browse your computer for a PNG skin texture
                      </div>
                    </div>
                  </button>

                  {stagedPath && (
                    <div className="px-3.5 py-2.5 rounded-xl bg-hyper-bg border border-hyper-border flex items-center justify-between gap-2 text-xs">
                      <span className="font-mono text-emerald-300 truncate">{stagedPath}</span>
                      <span className="text-[11px] text-slate-500 shrink-0">Ready</span>
                    </div>
                  )}
                </div>
              )}

              {/* TAB 3: CAPE */}
              {subTab === "cape" && (
                <div className="space-y-5">
                  <div>
                    <h2 className="text-base font-bold text-slate-100">
                      {t("skins.tabCape")}
                    </h2>
                    <p className="text-xs text-slate-400 mt-1">{t("skins.capeHelp")}</p>
                  </div>

                  <div className="flex flex-col sm:flex-row items-center gap-5">
                    {/* Cape texture crop (front + back planes of the 64×32 texture) */}
                    <div className="flex items-center gap-3">
                      {[
                        { label: "Front", offsetX: 1 },
                        { label: "Back", offsetX: 12 },
                      ].map((plane) => (
                        <div key={plane.label} className="text-center space-y-1.5">
                          <div
                            className="w-[100px] h-[160px] rounded-lg border border-hyper-border bg-hyper-bg/70 shadow-inner"
                            style={
                              capeDataUrl
                                ? {
                                    backgroundImage: `url("${capeDataUrl}")`,
                                    backgroundSize: "640px 320px",
                                    backgroundPosition: `-${plane.offsetX * 10}px -10px`,
                                    imageRendering: "pixelated",
                                  }
                                : undefined
                            }
                          >
                            {!capeDataUrl && (
                              <div className="w-full h-full flex items-center justify-center text-slate-600">
                                <Flag className="w-7 h-7" />
                              </div>
                            )}
                          </div>
                          <div className="text-[11px] text-slate-500">{plane.label}</div>
                        </div>
                      ))}
                    </div>

                    <div className="flex-1 w-full space-y-2.5">
                      <button
                        type="button"
                        onClick={handleChooseCape}
                        className="w-full py-5 px-4 rounded-xl border-2 border-dashed border-hyper-border hover:border-emerald-400/60 bg-hyper-bg/60 hover:bg-hyper-bg transition-all flex items-center justify-center gap-2.5 group"
                      >
                        <Upload className="w-5 h-5 text-emerald-400 group-hover:scale-105 transition-transform" />
                        <span className="text-xs font-semibold text-slate-200">
                          {stagedCapePath ? "Choose a different cape PNG" : "Choose cape PNG (64×32)"}
                        </span>
                      </button>

                      <div className="flex gap-2">
                        <button
                          type="button"
                          onClick={handleApplyCape}
                          disabled={savingCape || !stagedCapePath}
                          className="hc-btn-primary flex-1 justify-center text-xs"
                        >
                          {savingCape ? (
                            <>
                              <Loader2 className="w-4 h-4 animate-spin" />
                              {t("common.saving")}
                            </>
                          ) : (
                            <>
                              <Check className="w-4 h-4" />
                              {t("skins.applyCape")}
                            </>
                          )}
                        </button>
                        <button
                          type="button"
                          onClick={handleRemoveCape}
                          disabled={savingCape || (!account.capePath && !stagedCapePath)}
                          className="hc-btn-secondary text-xs hover:text-red-400 hover:border-red-500/40"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                          {t("skins.removeCape")}
                        </button>
                      </div>

                      <p className="text-[11px] text-slate-500">
                        {stagedCapePath ?? t("skins.noCape")}
                      </p>
                    </div>
                  </div>

                  <div className="p-3.5 rounded-xl bg-amber-500/5 border border-amber-500/25 text-[11px] text-slate-400 leading-relaxed">
                    Cape textures are local (CustomSkinLoader). Servers or launchers that do not
                    support CustomSkinLoader capes will still show the cape from your Microsoft
                    profile, if you own one.
                  </div>
                </div>
              )}

              {/* TAB 4: IN-GAME SYNC */}
              {subTab === "sync" && (
                <div className="space-y-5">
                  <div>
                    <h2 className="text-base font-bold text-slate-100">
                      In-Game Skin Sync (CustomSkinLoader)
                    </h2>
                    <p className="text-xs text-slate-400 mt-1">
                      Your applied skin loads directly from disk (
                      <code className="text-emerald-300 font-mono">LocalSkin</code> — works even if
                      the launcher is closed), while other players&apos; skins load from the enabled
                      platforms below.
                    </p>
                  </div>

                  <label className="flex items-center justify-between gap-4 p-4 rounded-xl bg-hyper-bg/80 border border-hyper-border cursor-pointer hover:border-slate-600 transition-colors">
                    <div>
                      <div className="text-sm font-semibold text-slate-100">
                        Enable In-Game Skin Sync (CustomSkinLoader)
                      </div>
                      <div className="text-xs text-slate-400 mt-0.5">
                        Auto-installs CustomSkinLoader for modded instances &amp; syncs your local
                        skin before launch. Applies from the next game launch.
                      </div>
                    </div>
                    <input
                      type="checkbox"
                      checked={settings?.enableMultiPlatformSkins ?? true}
                      disabled={savingSync}
                      onChange={(e) => handleToggleSync(e.target.checked)}
                      className="w-4 h-4 rounded border-hyper-border bg-hyper-panel text-emerald-500 shrink-0"
                    />
                  </label>

                  <div className="p-3.5 rounded-xl bg-cyan-500/5 border border-cyan-500/25 space-y-1.5">
                    <div className="text-[11px] font-semibold text-cyan-300">
                      How multi-platform skins work
                    </div>
                    <ul className="text-[11px] text-slate-400 space-y-1 list-disc pl-4">
                      <li>
                        Your applied skin is written to{" "}
                        <code className="text-emerald-300 font-mono">LocalSkin</code> and loaded
                        directly from disk in-game.
                      </li>
                      <li>
                        Other players are resolved from Mojang, Ely.by, LittleSkin and TLauncher.
                        Xyrios/SKLauncher profiles can be looked up by username or skin URL in the
                        <span className="text-slate-200"> By Username</span> tab.
                      </li>
                      <li>
                        A local PNG is never shared between launchers. For players on other
                        launchers to see your skin, publish it on Ely.by or LittleSkin and use the
                        same username.
                      </li>
                    </ul>
                  </div>

                  <div className="space-y-2.5">
                    <div className="text-xs font-semibold text-slate-300">
                      Other Players&apos; Skin Databases
                    </div>
                    <div className="grid grid-cols-2 gap-2.5">
                      {SYNC_PROVIDERS.map((prov) => {
                        const enabled = activeSyncProviders.includes(prov.id);
                        return (
                          <button
                            key={prov.id}
                            type="button"
                            disabled={savingSync}
                            onClick={() => handleToggleProvider(prov.id)}
                            className={`p-3 rounded-xl border text-left transition-all flex items-start justify-between gap-2 ${
                              enabled
                                ? "bg-emerald-500/10 border-emerald-500/40"
                                : "bg-hyper-bg/50 border-hyper-border opacity-60 hover:opacity-100"
                            }`}
                          >
                            <div>
                              <div className="text-xs font-bold text-slate-100">{prov.label}</div>
                              <div className="text-[11px] text-slate-400 mt-0.5">{prov.desc}</div>
                            </div>
                            <span
                              className={`w-4 h-4 rounded-full flex items-center justify-center shrink-0 mt-0.5 ${
                                enabled
                                  ? "bg-emerald-500 text-slate-950"
                                  : "border border-slate-600"
                              }`}
                            >
                              {enabled && <Check className="w-3 h-3 stroke-[3]" />}
                            </span>
                          </button>
                        );
                      })}
                    </div>
                  </div>
                </div>
              )}
            </div>

            {/* Bottom Action Bar (for Username & Upload tabs) */}
            {subTab !== "sync" && subTab !== "cape" && (
              <div className="pt-4 border-t border-hyper-border flex items-center justify-between gap-3 flex-wrap">
                <button
                  type="button"
                  onClick={handleResetDefault}
                  disabled={applying || (!stagedPath && !account.skinPath)}
                  className="hc-btn-secondary text-xs"
                >
                  <RotateCcw className="w-3.5 h-3.5" />
                  {t("skins.resetDefault")}
                </button>

                <button
                  type="button"
                  onClick={handleApplySkin}
                  disabled={applying}
                  className="hc-btn-primary px-6 py-2.5"
                >
                  {applying ? (
                    <>
                      <Loader2 className="w-4 h-4 animate-spin" />
                      {t("common.saving")}
                    </>
                  ) : (
                    <>
                      <Check className="w-4 h-4" />
                      {t("skins.applySkin")}
                    </>
                  )}
                </button>
              </div>
            )}
          </section>
        </div>
      </div>
    </div>
  );
}
