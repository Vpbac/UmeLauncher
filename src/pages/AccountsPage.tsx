import { useEffect, useState } from "react";
import {
  UserPlus,
  ShieldCheck,
  Check,
  Trash2,
  Copy,
  Loader2,
  Users,
  Sparkles,
  Upload,
  Save,
  Image as ImageIcon,
  X,
} from "lucide-react";
import type { Account } from "../types/launcher";
import { api } from "../api/safeTauri";
import { extractErrorMessage, formatDateShort } from "../utils/format";
import { useToast } from "../components/ToastProvider";
import { SkinPreview } from "../components/SkinPreview";

interface AccountsPageProps {
  accounts: Account[];
  activeAccountId: string | null;
  skinCache: Record<string, string | null>;
  onSkinLoaded: (accountId: string, dataUrl: string | null) => void;
  onAccountUpdated: (account: Account) => void;
  onCreateAccount: (username: string) => Promise<void>;
  onSwitchAccount: (accountId: string) => Promise<void>;
  onDeleteAccount: (accountId: string) => Promise<void>;
}

const USERNAME_REGEX = /^[a-zA-Z0-9_]{3,16}$/;

export function AccountsPage({
  accounts,
  activeAccountId,
  skinCache,
  onSkinLoaded,
  onAccountUpdated,
  onCreateAccount,
  onSwitchAccount,
  onDeleteAccount,
}: AccountsPageProps) {
  const { notify } = useToast();
  const [username, setUsername] = useState("");
  const [creating, setCreating] = useState(false);

  const [selectedAccountId, setSelectedAccountId] = useState<string | null>(activeAccountId);
  const selectedAccount =
    accounts.find((a) => a.id === selectedAccountId) ??
    accounts.find((a) => a.id === activeAccountId) ??
    accounts[0] ??
    null;

  // Local PNG Skin state
  const [skinModel, setSkinModel] = useState<"classic" | "slim">("classic");
  const [localSkinPath, setLocalSkinPath] = useState<string | null>(null);
  const [previewDataUrl, setPreviewDataUrl] = useState<string | null>(null);
  const [loadingSkin, setLoadingSkin] = useState(false);
  const [savingSkin, setSavingSkin] = useState(false);

  useEffect(() => {
    if (!selectedAccount) return;
    setSelectedAccountId(selectedAccount.id);
    setSkinModel(
      (selectedAccount.skinModel ?? "classic").toLowerCase() === "slim" ? "slim" : "classic"
    );
    setLocalSkinPath(selectedAccount.skinPath ?? null);

    if (!selectedAccount.skinPath) {
      setPreviewDataUrl(null);
      return;
    }

    if (skinCache[selectedAccount.id] !== undefined) {
      setPreviewDataUrl(skinCache[selectedAccount.id]);
      return;
    }

    let cancelled = false;
    setLoadingSkin(true);
    api
      .getLocalSkinDataUrl(selectedAccount.skinPath)
      .then((url) => {
        if (cancelled) return;
        setPreviewDataUrl(url);
        onSkinLoaded(selectedAccount.id, url);
      })
      .catch(() => {
        if (!cancelled) setPreviewDataUrl(null);
      })
      .finally(() => {
        if (!cancelled) setLoadingSkin(false);
      });

    return () => {
      cancelled = true;
    };
  }, [selectedAccount?.id, selectedAccount?.skinPath]);

  const trimmed = username.trim();
  const isValid = USERNAME_REGEX.test(trimmed);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!isValid) {
      notify("Invalid username", {
        description: "Use 3–16 letters, numbers, or underscores (no spaces).",
        variant: "warning",
      });
      return;
    }
    setCreating(true);
    try {
      await onCreateAccount(trimmed);
      setUsername("");
    } catch (err) {
      notify("Failed to create offline account", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setCreating(false);
    }
  };

  const handleChoosePng = async () => {
    try {
      const picked = await api.pickSkinPngFile();
      if (!picked) return;
      setLocalSkinPath(picked);
      setLoadingSkin(true);
      try {
        const dataUrl = await api.getLocalSkinDataUrl(picked);
        setPreviewDataUrl(dataUrl);
      } finally {
        setLoadingSkin(false);
      }
    } catch (err) {
      notify("Failed to read PNG skin", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    }
  };

  const handleSaveSkin = async () => {
    if (!selectedAccount) return;
    setSavingSkin(true);
    try {
      const updated = await api.setAccountSkin(selectedAccount.id, localSkinPath, skinModel);
      onAccountUpdated(updated);
      const dataUrl = updated.skinPath
        ? await api.getLocalSkinDataUrl(updated.skinPath).catch(() => null)
        : null;
      setPreviewDataUrl(dataUrl);
      onSkinLoaded(updated.id, dataUrl);
      notify(`Saved local skin for ${updated.username}`, {
        description: updated.skinPath ? `Model: ${skinModel}` : "Cleared custom skin",
        variant: "success",
      });
    } catch (err) {
      notify("Failed to save skin", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setSavingSkin(false);
    }
  };

  const handleClearSkin = async () => {
    if (!selectedAccount) return;
    setSavingSkin(true);
    try {
      const updated = await api.setAccountSkin(selectedAccount.id, null, skinModel);
      onAccountUpdated(updated);
      setLocalSkinPath(null);
      setPreviewDataUrl(null);
      onSkinLoaded(updated.id, null);
      notify(`Cleared skin for ${updated.username}`, { variant: "info" });
    } catch (err) {
      notify("Failed to clear skin", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setSavingSkin(false);
    }
  };

  return (
    <div className="h-full flex flex-col overflow-hidden">
      <header className="px-7 pt-6 pb-4 border-b border-hyper-border/70">
        <h1 className="text-2xl font-bold tracking-tight text-slate-100 flex items-center gap-2.5">
          <Users className="w-6 h-6 text-purple-400" />
          Offline Accounts
        </h1>
        <p className="text-xs text-slate-400 mt-1">
          Play singleplayer, LAN, and offline-mode servers instantly — with optional local .PNG
          skin preview.
        </p>
      </header>

      <div className="flex-1 overflow-y-auto px-7 py-6">
        <div className="grid grid-cols-1 xl:grid-cols-12 gap-6 max-w-6xl">
          {/* Left Column: Create + Accounts List */}
          <div className="xl:col-span-7 space-y-5">
            <section className="hc-card p-5 border-purple-500/30 bg-gradient-to-br from-hyper-panel via-hyper-panel to-purple-950/20 space-y-4">
              <div className="flex items-start gap-3">
                <div className="w-10 h-10 rounded-xl bg-purple-500/15 border border-purple-500/30 flex items-center justify-center text-purple-300 shrink-0">
                  <ShieldCheck className="w-5 h-5" />
                </div>
                <div>
                  <h2 className="text-base font-bold text-slate-100">
                    Create Offline Profile (Instant UUID v3)
                  </h2>
                  <p className="text-xs text-slate-400 mt-0.5">
                    Generates standard{" "}
                    <code className="text-purple-300 font-mono">OfflinePlayer:&lt;name&gt;</code>{" "}
                    UUIDs so your saves and LAN playerdata stay consistent.
                  </p>
                </div>
              </div>

              <form onSubmit={handleSubmit} className="flex flex-col sm:flex-row gap-2.5">
                <input
                  type="text"
                  value={username}
                  onChange={(e) => setUsername(e.target.value)}
                  placeholder="Enter offline username (3–16 chars, e.g. SteveVN_01)..."
                  maxLength={16}
                  className="hc-input flex-1"
                />
                <button
                  type="submit"
                  disabled={creating || !isValid}
                  className="hc-btn-primary px-5 shrink-0"
                >
                  {creating ? (
                    <>
                      <Loader2 className="w-4 h-4 animate-spin" />
                      Creating...
                    </>
                  ) : (
                    <>
                      <UserPlus className="w-4 h-4" />
                      Add Profile
                    </>
                  )}
                </button>
              </form>
              {username.length > 0 && !isValid && (
                <p className="text-[11px] text-amber-300">
                  Username must be 3–16 characters using only A–Z, 0–9, and underscores (_).
                </p>
              )}
            </section>

            <section className="space-y-3">
              <h3 className="text-sm font-bold text-slate-200">
                Saved Profiles ({accounts.length})
              </h3>

              {accounts.length === 0 ? (
                <div className="hc-card p-10 text-center">
                  <Sparkles className="w-8 h-8 text-slate-600 mx-auto mb-2" />
                  <div className="text-sm font-semibold text-slate-300">
                    No offline profiles yet
                  </div>
                  <p className="text-xs text-slate-500 mt-1">
                    Create one above to start playing immediately.
                  </p>
                </div>
              ) : (
                <div className="space-y-3">
                  {accounts.map((acc) => {
                    const isActive = acc.id === activeAccountId;
                    const isSelected = selectedAccount?.id === acc.id;
                    const cachedUrl = skinCache[acc.id];

                    return (
                      <div
                        key={acc.id}
                        onClick={() => setSelectedAccountId(acc.id)}
                        className={`hc-card p-4 flex flex-col sm:flex-row sm:items-center justify-between gap-4 cursor-pointer transition-all ${
                          isSelected
                            ? "border-cyan-400/60 bg-hyper-panel"
                            : isActive
                              ? "border-emerald-500/40"
                              : "hover:border-slate-600"
                        }`}
                      >
                        <div className="flex items-center gap-3.5 min-w-0">
                          <SkinPreview
                            username={acc.username}
                            skinDataUrl={cachedUrl}
                            model={acc.skinModel}
                            variant="head"
                            size={44}
                          />

                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-2 flex-wrap">
                              <span className="text-sm font-bold text-slate-100 truncate">
                                {acc.username}
                              </span>
                              {isActive && (
                                <span className="hc-badge bg-emerald-500/20 text-emerald-300 border border-emerald-500/40">
                                  <Check className="w-3 h-3" />
                                  Active
                                </span>
                              )}
                              {acc.skinPath && (
                                <span className="hc-badge bg-cyan-500/15 text-cyan-300 border border-cyan-500/30">
                                  Local PNG
                                </span>
                              )}
                            </div>

                            <div className="mt-1 flex items-center gap-1.5">
                              <code className="text-[11px] font-mono text-slate-400 truncate">
                                {acc.uuid}
                              </code>
                              <button
                                onClick={(e) => {
                                  e.stopPropagation();
                                  navigator.clipboard.writeText(acc.uuid);
                                  notify("Copied Offline UUID", { variant: "info" });
                                }}
                                className="text-slate-500 hover:text-slate-200 transition-colors shrink-0"
                                title="Copy UUID"
                              >
                                <Copy className="w-3 h-3" />
                              </button>
                            </div>

                            <div className="text-[11px] text-slate-500 mt-0.5">
                              Created {formatDateShort(acc.createdAt)} • Last used{" "}
                              {formatDateShort(acc.lastUsedAt)}
                            </div>
                          </div>
                        </div>

                        <div className="flex items-center justify-end gap-2 shrink-0">
                          {!isActive && (
                            <button
                              onClick={(e) => {
                                e.stopPropagation();
                                onSwitchAccount(acc.id);
                              }}
                              className="hc-btn-primary py-1.5 px-3 text-xs"
                            >
                              <Check className="w-3.5 h-3.5" />
                              Use
                            </button>
                          )}
                          <button
                            onClick={(e) => {
                              e.stopPropagation();
                              onDeleteAccount(acc.id);
                            }}
                            className="hc-btn-secondary py-1.5 px-2.5 text-xs hover:text-red-400 hover:border-red-500/40"
                            title="Delete Profile"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </section>
          </div>

          {/* Right Column: Compact Local Skin (.PNG) Panel */}
          <div className="xl:col-span-5">
            <section className="hc-card p-5 space-y-4 border-cyan-500/30 sticky top-0">
              <div className="flex items-center gap-2">
                <ImageIcon className="w-5 h-5 text-cyan-400" />
                <div>
                  <h2 className="text-base font-bold text-slate-100">Local Skin (.PNG)</h2>
                  <p className="text-[11px] text-slate-400">
                    {selectedAccount
                      ? `Local skin for ${selectedAccount.username}`
                      : "Select or create a profile"}
                  </p>
                </div>
              </div>

              {!selectedAccount ? (
                <div className="py-16 text-center text-xs text-slate-500">
                  Create an offline profile to attach a local .PNG skin.
                </div>
              ) : (
                <>
                  {/* Live Full-Body Canvas Preview */}
                  <div className="p-5 rounded-xl bg-gradient-to-b from-hyper-bg via-[#0d1220] to-hyper-bg border border-hyper-border flex flex-col items-center justify-center relative min-h-[210px]">
                    {loadingSkin && (
                      <div className="absolute top-3 right-3 inline-flex items-center gap-1.5 text-[11px] text-cyan-300 bg-hyper-panel/90 px-2 py-1 rounded-md border border-hyper-border">
                        <Loader2 className="w-3 h-3 animate-spin" />
                        Loading...
                      </div>
                    )}
                    <SkinPreview
                      username={selectedAccount.username}
                      skinDataUrl={previewDataUrl}
                      model={skinModel}
                      variant="body"
                      size={160}
                    />
                    <div className="mt-3 text-xs font-semibold text-slate-200">
                      {selectedAccount.username}
                    </div>
                    <div className="text-[11px] text-slate-400 truncate max-w-full">
                      {localSkinPath
                        ? localSkinPath.split(/[\\/]/).pop()
                        : `Default ${skinModel === "slim" ? "Slim (Alex)" : "Classic (Steve)"}`}
                    </div>
                  </div>

                  {/* Choose PNG + Model Toggle */}
                  <div className="grid grid-cols-2 gap-3">
                    <div>
                      <label className="block text-xs font-semibold text-slate-300 mb-1.5">
                        Skin File (64×64 / 64×32)
                      </label>
                      <button
                        type="button"
                        onClick={handleChoosePng}
                        className="hc-btn-secondary w-full text-xs py-2"
                      >
                        <Upload className="w-3.5 h-3.5 text-emerald-400" />
                        Choose PNG
                      </button>
                    </div>

                    <div>
                      <label className="block text-xs font-semibold text-slate-300 mb-1.5">
                        Character Model
                      </label>
                      <div className="grid grid-cols-2 gap-1 p-1 rounded-lg bg-hyper-bg border border-hyper-border">
                        <button
                          type="button"
                          onClick={() => setSkinModel("classic")}
                          className={`py-1 rounded-md text-[11px] font-semibold transition-colors ${
                            skinModel === "classic"
                              ? "bg-hyper-accent text-slate-950"
                              : "text-slate-400 hover:text-slate-200"
                          }`}
                        >
                          Classic
                        </button>
                        <button
                          type="button"
                          onClick={() => setSkinModel("slim")}
                          className={`py-1 rounded-md text-[11px] font-semibold transition-colors ${
                            skinModel === "slim"
                              ? "bg-hyper-accent text-slate-950"
                              : "text-slate-400 hover:text-slate-200"
                          }`}
                        >
                          Slim
                        </button>
                      </div>
                    </div>
                  </div>

                  {localSkinPath && (
                    <div className="text-[11px] font-mono text-emerald-300/90 bg-hyper-bg px-3 py-2 rounded-lg border border-emerald-500/30 truncate">
                      {localSkinPath}
                    </div>
                  )}

                  {/* Save PNG & Clear Buttons */}
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={handleSaveSkin}
                      disabled={savingSkin}
                      className="hc-btn-primary flex-1 py-2.5"
                    >
                      {savingSkin ? (
                        <>
                          <Loader2 className="w-4 h-4 animate-spin" />
                          Saving...
                        </>
                      ) : (
                        <>
                          <Save className="w-4 h-4" />
                          Save PNG
                        </>
                      )}
                    </button>
                    <button
                      type="button"
                      onClick={handleClearSkin}
                      disabled={savingSkin || (!localSkinPath && !selectedAccount.skinPath)}
                      className="hc-btn-secondary py-2.5 px-4"
                      title="Clear custom skin"
                    >
                      <X className="w-4 h-4" />
                      Clear
                    </button>
                  </div>
                </>
              )}
            </section>
          </div>
        </div>
      </div>
    </div>
  );
}
