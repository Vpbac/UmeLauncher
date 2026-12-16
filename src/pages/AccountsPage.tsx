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
  Shirt,
  Globe2,
  KeyRound,
  ExternalLink,
  X,
} from "lucide-react";
import type { Account, MicrosoftDeviceCode } from "../types/launcher";
import { extractErrorMessage, formatDateShort } from "../utils/format";
import { useToast } from "../components/ToastProvider";
import { SkinPreview } from "../components/SkinPreview";
import { api } from "../api/safeTauri";
import { useI18n } from "../i18n";

interface AccountsPageProps {
  accounts: Account[];
  activeAccountId: string | null;
  skinCache: Record<string, string | null>;
  onCreateAccount: (username: string) => Promise<void>;
  onSwitchAccount: (accountId: string) => Promise<void>;
  onDeleteAccount: (accountId: string) => Promise<void>;
  onCustomizeSkin: (accountId: string) => void;
  onMicrosoftAccountLinked: (account: Account) => Promise<void>;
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
  onMicrosoftAccountLinked,
}: AccountsPageProps) {
  const { notify } = useToast();
  const { t } = useI18n();
  const [username, setUsername] = useState("");
  const [creating, setCreating] = useState(false);
  const [msStarting, setMsStarting] = useState(false);
  const [deviceCode, setDeviceCode] = useState<MicrosoftDeviceCode | null>(null);
  const [deviceStatus, setDeviceStatus] = useState("");
  const [deviceError, setDeviceError] = useState<string | null>(null);

  // Custom Yggdrasil / UmeAuth server login state
  const [customUrl, setCustomUrl] = useState("http://127.0.0.1:8080");
  const [customUser, setCustomUser] = useState("");
  const [customPass, setCustomPass] = useState("");
  const [customBusy, setCustomBusy] = useState(false);

  const handleCustomAuth = async (isRegister: boolean) => {
    if (!customUrl.trim() || !customUser.trim() || !customPass) return;
    setCustomBusy(true);
    try {
      const acc = isRegister
        ? await api.registerCustomAuthServer(customUrl.trim(), customUser.trim(), customPass)
        : await api.loginCustomAuthServer(customUrl.trim(), customUser.trim(), customPass);
      setCustomPass("");
      await onMicrosoftAccountLinked(acc);
      notify(isRegister ? "Đăng ký & đăng nhập thành công" : "Đăng nhập Server riêng thành công", {
        description: `${acc.username} (${acc.authServerUrl ?? customUrl.trim()})`,
        variant: "success",
      });
    } catch (err) {
      notify(isRegister ? "Đăng ký thất bại" : "Đăng nhập thất bại", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setCustomBusy(false);
    }
  };

  const trimmed = username.trim();
  const isValid = USERNAME_REGEX.test(trimmed);

  useEffect(() => {
    if (!deviceCode) return;
    let cancelled = false;
    let timer: number | undefined;

    const poll = async () => {
      try {
        const res = await api.pollMicrosoftLogin(deviceCode.flowId);
        if (cancelled) return;
        setDeviceStatus(res.message ?? "");
        if (res.status === "success" && res.account) {
          await onMicrosoftAccountLinked(res.account);
          setDeviceCode(null);
          setDeviceError(null);
          notify(t("accounts.deviceSuccess"), {
            description: res.account.username,
            variant: "success",
          });
          return;
        }
        if (res.status === "error") {
          setDeviceError(res.message ?? t("accounts.deviceExpired"));
          return;
        }
        timer = window.setTimeout(
          poll,
          Math.max(3, res.interval ?? deviceCode.interval) * 1000
        );
      } catch (err) {
        if (!cancelled) setDeviceError(extractErrorMessage(err));
      }
    };

    timer = window.setTimeout(poll, Math.max(3, deviceCode.interval) * 1000);
    return () => {
      cancelled = true;
      if (timer) window.clearTimeout(timer);
    };
  }, [deviceCode?.flowId, notify, onMicrosoftAccountLinked, t]);

  const handleMicrosoftLogin = async () => {
    setMsStarting(true);
    setDeviceError(null);
    try {
      const code = await api.startMicrosoftLogin();
      setDeviceCode(code);
      setDeviceStatus(code.message);
    } catch (err) {
      notify("Microsoft login failed", {
        description: extractErrorMessage(err),
        variant: "error",
      });
    } finally {
      setMsStarting(false);
    }
  };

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
          {t("accounts.title")}
        </h1>
        <p className="text-xs text-slate-400 mt-1">{t("accounts.subtitle")}</p>
      </header>

      <div className="flex-1 overflow-y-auto px-7 py-6 space-y-6 max-w-5xl">
        {/* Microsoft Premium Login */}
        <section className="hc-card p-5 border-emerald-500/30 bg-gradient-to-br from-hyper-panel via-hyper-panel to-emerald-950/20 space-y-4">
          <div className="flex items-start gap-3">
            <div className="w-10 h-10 rounded-xl bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-300 shrink-0">
              <Globe2 className="w-5 h-5" />
            </div>
            <div className="min-w-0 flex-1">
              <h2 className="text-base font-bold text-slate-100">
                {t("accounts.premiumTitle")}
              </h2>
              <p className="text-xs text-slate-400 mt-0.5">{t("accounts.premiumHelp")}</p>
            </div>
          </div>

          <button
            type="button"
            onClick={handleMicrosoftLogin}
            disabled={msStarting || !!deviceCode}
            className="hc-btn-primary px-5"
          >
            {msStarting ? (
              <>
                <Loader2 className="w-4 h-4 animate-spin" />
                {t("accounts.premiumStarting")}
              </>
            ) : (
              <>
                <ShieldCheck className="w-4 h-4" />
                {t("accounts.premiumButton")}
              </>
            )}
          </button>
        </section>

        {/* Custom Yggdrasil / UmeAuth Server Login (Ely.by-style for fixed server) */}
        <section className="hc-card p-5 border-emerald-500/30 bg-gradient-to-br from-hyper-panel via-hyper-panel to-emerald-950/20 space-y-4">
          <div className="flex items-start gap-3">
            <div className="w-10 h-10 rounded-xl bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-300 shrink-0">
              <ShieldCheck className="w-5 h-5" />
            </div>
            <div>
              <h2 className="text-base font-bold text-slate-100">
                Server riêng — UmeAuth / Yggdrasil (kiểu Ely.by)
              </h2>
              <p className="text-xs text-slate-400 mt-0.5">
                Đăng nhập hoặc đăng ký trực tiếp vào máy chủ xác thực cố định của bạn. Tự động gắn{" "}
                <code>authlib-injector</code> khi bấm PLAY — vào server không cần <code>/login</code>.
              </p>
            </div>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
            <input
              type="text"
              value={customUrl}
              onChange={(e) => setCustomUrl(e.target.value)}
              placeholder="URL Auth Server (vd: https://auth.domain.com)"
              className="hc-input text-xs"
            />
            <input
              type="text"
              value={customUser}
              onChange={(e) => setCustomUser(e.target.value)}
              placeholder="Tên nhân vật (3–16 ký tự)"
              maxLength={16}
              className="hc-input text-xs"
            />
            <input
              type="password"
              value={customPass}
              onChange={(e) => setCustomPass(e.target.value)}
              placeholder="Mật khẩu (tối thiểu 8 ký tự)"
              className="hc-input text-xs"
            />
          </div>

          <div className="flex items-center gap-2.5">
            <button
              type="button"
              onClick={() => handleCustomAuth(false)}
              disabled={customBusy || !customUrl.trim() || !customUser.trim() || !customPass}
              className="hc-btn-primary px-5 text-xs"
            >
              {customBusy ? <Loader2 className="w-4 h-4 animate-spin" /> : <ShieldCheck className="w-4 h-4" />}
              Đăng nhập
            </button>
            <button
              type="button"
              onClick={() => handleCustomAuth(true)}
              disabled={customBusy || !customUrl.trim() || !customUser.trim() || customPass.length < 8}
              className="hc-btn-secondary px-4 text-xs"
            >
              <UserPlus className="w-4 h-4" />
              Đăng ký tài khoản mới
            </button>
          </div>
        </section>

        {/* Quick Create Card */}
        <section className="hc-card p-5 border-purple-500/30 bg-gradient-to-br from-hyper-panel via-hyper-panel to-purple-950/20 space-y-4">
          <div className="flex items-start gap-3">
            <div className="w-10 h-10 rounded-xl bg-purple-500/15 border border-purple-500/30 flex items-center justify-center text-purple-300 shrink-0">
              <ShieldCheck className="w-5 h-5" />
            </div>
            <div>
              <h2 className="text-base font-bold text-slate-100">
                {t("accounts.offlineTitle")}
              </h2>
              <p className="text-xs text-slate-400 mt-0.5">{t("accounts.offlineHelp")}</p>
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
                  {t("accounts.addOffline")}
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
            {t("accounts.savedProfiles")} ({accounts.length})
          </h3>

          {accounts.length === 0 ? (
            <div className="hc-card p-10 text-center">
              <Sparkles className="w-8 h-8 text-slate-600 mx-auto mb-2" />
              <div className="text-sm font-semibold text-slate-300">
                {t("accounts.noProfiles")}
              </div>
              <p className="text-xs text-slate-500 mt-1">
                {t("accounts.noProfilesHelp")}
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
                              {t("accounts.active")}
                            </span>
                          )}
                          {acc.accountType === "microsoft" && (
                            <span className="hc-badge bg-sky-500/15 text-sky-300 border border-sky-500/30">
                              <ShieldCheck className="w-3 h-3" />
                              Premium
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
                        {t("accounts.customizeSkin")}
                      </button>

                      <div className="flex items-center gap-2">
                        {!isActive && (
                          <button
                            onClick={() => onSwitchAccount(acc.id)}
                            className="hc-btn-primary py-1.5 px-3.5 text-xs"
                          >
                            <Check className="w-3.5 h-3.5" />
                            {t("accounts.setActive")}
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

      {/* Microsoft device-code modal */}
      {deviceCode && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-sm p-4">
          <div className="hc-card w-full max-w-md p-6 space-y-4 border-sky-500/30">
            <div className="flex items-start justify-between gap-3">
              <div className="flex items-center gap-2.5">
                <div className="w-9 h-9 rounded-xl bg-sky-500/15 border border-sky-500/30 flex items-center justify-center text-sky-300">
                  <KeyRound className="w-4.5 h-4.5" />
                </div>
                <h2 className="text-base font-bold text-slate-100">
                  {t("accounts.deviceTitle")}
                </h2>
              </div>
              <button
                type="button"
                onClick={() => {
                  setDeviceCode(null);
                  setDeviceError(null);
                }}
                className="text-slate-500 hover:text-slate-200 transition-colors"
                title={t("common.close")}
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="space-y-3 text-xs text-slate-300">
              <div>
                <div className="text-slate-400 mb-1">{t("accounts.deviceStep1")}</div>
                <button
                  type="button"
                  onClick={() => api.openExternal(deviceCode.verificationUri)}
                  className="hc-btn-secondary w-full justify-center py-2 text-xs"
                >
                  <ExternalLink className="w-3.5 h-3.5" />
                  {deviceCode.verificationUri}
                </button>
              </div>
              <div>
                <div className="text-slate-400 mb-1">{t("accounts.deviceStep2")}</div>
                <div className="flex items-center gap-2">
                  <div className="flex-1 rounded-xl border border-sky-500/40 bg-sky-500/10 px-4 py-3 text-center font-mono text-xl font-bold tracking-[0.25em] text-sky-200 select-all">
                    {deviceCode.userCode}
                  </div>
                  <button
                    type="button"
                    onClick={() => {
                      navigator.clipboard.writeText(deviceCode.userCode);
                      notify(t("common.copied"), { variant: "success" });
                    }}
                    className="hc-btn-secondary py-3 px-3"
                    title={t("common.copy")}
                  >
                    <Copy className="w-4 h-4" />
                  </button>
                </div>
              </div>
            </div>

            {deviceError ? (
              <div className="rounded-xl border border-red-500/40 bg-red-500/10 px-3 py-2.5 text-xs text-red-300">
                {deviceError}
              </div>
            ) : (
              <div className="flex items-center gap-2 text-xs text-slate-400">
                <Loader2 className="w-3.5 h-3.5 animate-spin text-sky-300" />
                {deviceStatus || t("accounts.deviceWaiting")}
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
