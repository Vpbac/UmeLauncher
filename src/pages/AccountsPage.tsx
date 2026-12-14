import { useState } from "react";
import {
  UserPlus,
  ShieldCheck,
  Check,
  Trash2,
  Copy,
  Loader2,
  Users,
  Sparkles,
  Shirt,
} from "lucide-react";
import type { Account } from "../types/launcher";
import { extractErrorMessage, formatDateShort } from "../utils/format";
import { useToast } from "../components/ToastProvider";
import { SkinPreview } from "../components/SkinPreview";

interface AccountsPageProps {
  accounts: Account[];
  activeAccountId: string | null;
  skinCache: Record<string, string | null>;
  onCreateAccount: (username: string) => Promise<void>;
  onSwitchAccount: (accountId: string) => Promise<void>;
  onDeleteAccount: (accountId: string) => Promise<void>;
  onCustomizeSkin: (accountId: string) => void;
}

const USERNAME_REGEX = /^[a-zA-Z0-9_]{3,16}$/;

export function AccountsPage({
  accounts,
  activeAccountId,
  skinCache,
  onCreateAccount,
  onSwitchAccount,
  onDeleteAccount,
  onCustomizeSkin,
}: AccountsPageProps) {
  const { notify } = useToast();
  const [username, setUsername] = useState("");
  const [creating, setCreating] = useState(false);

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

  return (
    <div className="h-full flex flex-col overflow-hidden">
      <header className="px-7 pt-6 pb-4 border-b border-hyper-border/70">
        <h1 className="text-2xl font-bold tracking-tight text-slate-100 flex items-center gap-2.5">
          <Users className="w-6 h-6 text-purple-400" />
          Offline Accounts
        </h1>
        <p className="text-xs text-slate-400 mt-1">
          Play singleplayer, LAN, and offline-mode servers instantly — no Microsoft login required.
        </p>
      </header>

      <div className="flex-1 overflow-y-auto px-7 py-6 space-y-6 max-w-5xl">
        {/* Quick Create Card */}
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
                <code className="text-purple-300 font-mono">OfflinePlayer:&lt;name&gt;</code> UUIDs
                so your saves, skins, and LAN playerdata stay consistent.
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
                  Add Offline Profile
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

        {/* Accounts Grid */}
        <section className="space-y-3">
          <h3 className="text-sm font-bold text-slate-200">
            Saved Profiles ({accounts.length})
          </h3>

          {accounts.length === 0 ? (
            <div className="hc-card p-10 text-center">
              <Sparkles className="w-8 h-8 text-slate-600 mx-auto mb-2" />
              <div className="text-sm font-semibold text-slate-300">No offline profiles yet</div>
              <p className="text-xs text-slate-500 mt-1">
                Create one above to start playing immediately.
              </p>
            </div>
          ) : (
            <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
              {accounts.map((acc) => {
                const isActive = acc.id === activeAccountId;
                const cachedUrl = skinCache[acc.id];
                return (
                  <div
                    key={acc.id}
                    className={`hc-card p-4 flex flex-col justify-between gap-4 transition-all ${
                      isActive ? "border-emerald-500/50 shadow-glow" : ""
                    }`}
                  >
                    <div className="flex items-start gap-3.5">
                      <SkinPreview
                        username={acc.username}
                        skinDataUrl={cachedUrl}
                        model={acc.skinModel}
                        variant="head"
                        size={48}
                      />

                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2 flex-wrap">
                          <span className="text-base font-bold text-slate-100 truncate">
                            {acc.username}
                          </span>
                          {isActive && (
                            <span className="hc-badge bg-emerald-500/20 text-emerald-300 border border-emerald-500/40">
                              <Check className="w-3 h-3" />
                              Active
                            </span>
                          )}
                          <span className="hc-badge bg-purple-500/15 text-purple-300 border border-purple-500/30 capitalize">
                            {acc.accountType}
                          </span>
                        </div>

                        <div className="mt-1.5 flex items-center gap-1.5">
                          <code className="text-[11px] font-mono text-slate-400 truncate">
                            {acc.uuid}
                          </code>
                          <button
                            onClick={() => {
                              navigator.clipboard.writeText(acc.uuid);
                              notify("Copied Offline UUID", { variant: "info" });
                            }}
                            className="text-slate-500 hover:text-slate-200 transition-colors shrink-0"
                            title="Copy UUID"
                          >
                            <Copy className="w-3 h-3" />
                          </button>
                        </div>

                        <div className="text-[11px] text-slate-500 mt-1">
                          Created {formatDateShort(acc.createdAt)} • Last used{" "}
                          {formatDateShort(acc.lastUsedAt)}
                        </div>
                      </div>
                    </div>

                    <div className="flex items-center justify-between gap-2 pt-3 border-t border-hyper-border/60">
                      <button
                        onClick={() => onCustomizeSkin(acc.id)}
                        className="hc-btn-secondary py-1.5 px-3 text-xs hover:border-emerald-500/40"
                      >
                        <Shirt className="w-3.5 h-3.5 text-emerald-400" />
                        Customize Skin
                      </button>

                      <div className="flex items-center gap-2">
                        {!isActive && (
                          <button
                            onClick={() => onSwitchAccount(acc.id)}
                            className="hc-btn-primary py-1.5 px-3.5 text-xs"
                          >
                            <Check className="w-3.5 h-3.5" />
                            Set Active
                          </button>
                        )}
                        <button
                          onClick={() => onDeleteAccount(acc.id)}
                          className="hc-btn-secondary py-1.5 px-2.5 text-xs hover:text-red-400 hover:border-red-500/40"
                          title="Delete Account"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
