import { useState, useRef, useEffect } from "react";
import {
  Boxes,
  Compass,
  Cpu,
  Users,
  Shirt,
  Settings,
  ChevronUp,
  Plus,
  Check,
  MemoryStick,
  Activity,
} from "lucide-react";
import type { Account, SystemSpecs } from "../types/launcher";
import { formatMb } from "../utils/format";
import { SkinPreview } from "./SkinPreview";
import { useI18n } from "../i18n";

export type NavTab = "instances" | "discover" | "optimizer" | "accounts" | "skins" | "settings";

interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  accounts: Account[];
  activeAccount: Account | null;
  skinCache: Record<string, string | null>;
  onSwitchAccount: (accountId: string) => void;
  onQuickCreateAccount: (username: string) => Promise<void>;
  systemSpecs: SystemSpecs | null;
  runningCount: number;
  instanceCount: number;
}

const NAV_ITEMS: {
  id: NavTab;
  labelKey: string;
  sublabelKey: string;
  icon: typeof Boxes;
}[] = [
  { id: "instances", labelKey: "nav.instances", sublabelKey: "nav.instancesSub", icon: Boxes },
  { id: "discover", labelKey: "nav.discover", sublabelKey: "nav.discoverSub", icon: Compass },
  { id: "optimizer", labelKey: "nav.optimizer", sublabelKey: "nav.optimizerSub", icon: Cpu },
  { id: "accounts", labelKey: "nav.accounts", sublabelKey: "nav.accountsSub", icon: Users },
  { id: "skins", labelKey: "nav.skins", sublabelKey: "nav.skinsSub", icon: Shirt },
  { id: "settings", labelKey: "nav.settings", sublabelKey: "nav.settingsSub", icon: Settings },
];

export function Sidebar({
  activeTab,
  onSelectTab,
  accounts,
  activeAccount,
  skinCache,
  onSwitchAccount,
  onQuickCreateAccount,
  systemSpecs,
  runningCount,
  instanceCount,
}: SidebarProps) {
  const { t } = useI18n();
  const [accountMenuOpen, setAccountMenuOpen] = useState(false);
  const [quickUsername, setQuickUsername] = useState("");
  const [creating, setCreating] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onClickOutside = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setAccountMenuOpen(false);
      }
    };
    if (accountMenuOpen) {
      document.addEventListener("mousedown", onClickOutside);
    }
    return () => document.removeEventListener("mousedown", onClickOutside);
  }, [accountMenuOpen]);

  const handleQuickAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = quickUsername.trim();
    if (trimmed.length < 3) return;
    setCreating(true);
    try {
      await onQuickCreateAccount(trimmed);
      setQuickUsername("");
      setAccountMenuOpen(false);
    } finally {
      setCreating(false);
    }
  };

  const activeSkin = activeAccount ? skinCache[activeAccount.id] : undefined;
  const ramUsedPct = systemSpecs
    ? Math.min(
        100,
        Math.max(
          0,
          Math.round(
            ((systemSpecs.totalMemoryMb - systemSpecs.availableMemoryMb) /
              Math.max(1, systemSpecs.totalMemoryMb)) *
              100
          )
        )
      )
    : 0;

  return (
    <aside className="w-60 shrink-0 h-full bg-hyper-surface border-r border-hyper-border flex flex-col justify-between select-none">
      {/* Brand Header */}
      <div>
        <div className="px-4 pt-5 pb-4 flex items-center gap-3">
          <div className="w-10 h-10 rounded-xl bg-hyper-panel border border-hyper-border flex items-center justify-center shadow-glow shrink-0 overflow-hidden">
            <img
              src="/icon.png"
              alt="UmeLauncher"
              className="w-9 h-9 rounded-xl object-cover"
            />
          </div>
          <div className="min-w-0">
            <div className="font-bold text-base tracking-tight bg-gradient-to-r from-emerald-300 via-cyan-300 to-emerald-400 bg-clip-text text-transparent">
              UmeLauncher
            </div>
            <div className="text-[11px] text-slate-400 font-medium flex items-center gap-1.5">
              <span>by VPBAC</span>
              <span className="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 animate-pulse" />
            </div>
          </div>
        </div>

        {/* Navigation */}
        <nav className="px-2.5 mt-1 space-y-1">
          {NAV_ITEMS.map((item) => {
            const Icon = item.icon;
            const isActive = activeTab === item.id;
            return (
              <button
                key={item.id}
                onClick={() => onSelectTab(item.id)}
                className={`w-full flex items-center gap-3 px-3 py-2.5 rounded-xl text-left transition-all group ${
                  isActive
                    ? "bg-hyper-accent/15 text-emerald-300 border border-hyper-accent/30 shadow-glow"
                    : "text-slate-400 hover:text-slate-100 hover:bg-hyper-panel/70 border border-transparent"
                }`}
              >
                <Icon
                  className={`w-4 h-4 shrink-0 transition-colors ${
                    isActive ? "text-emerald-400" : "text-slate-400 group-hover:text-slate-200"
                  }`}
                />
                <div className="flex-1 min-w-0">
                  <div className="text-sm font-semibold leading-tight truncate">
                    {t(item.labelKey)}
                  </div>
                  <div className="text-[11px] text-slate-500 truncate">{t(item.sublabelKey)}</div>
                </div>
                {item.id === "instances" && (
                  <span
                    className={`text-[11px] px-1.5 py-0.5 rounded-md font-semibold ${
                      runningCount > 0
                        ? "bg-emerald-500/20 text-emerald-300"
                        : "bg-hyper-bg text-slate-400"
                    }`}
                  >
                    {runningCount > 0 ? `${runningCount} LIVE` : instanceCount}
                  </span>
                )}
              </button>
            );
          })}
        </nav>
      </div>

      {/* Bottom Area: Quick System Indicator + Active Account Switcher */}
      <div className="p-3 space-y-2.5 border-t border-hyper-border/70">
        {systemSpecs && (
          <button
            onClick={() => onSelectTab("optimizer")}
            className="w-full p-2.5 rounded-xl bg-hyper-bg/80 border border-hyper-border/80 hover:border-cyan-500/40 transition-colors text-left"
          >
            <div className="flex items-center justify-between text-[11px] text-slate-400 mb-1.5">
              <span className="inline-flex items-center gap-1 font-medium text-cyan-300">
                <Activity className="w-3 h-3" />
                System
              </span>
              <span className="font-mono text-[10px]">
                {systemSpecs.cpuCores}C/{systemSpecs.cpuThreads}T
              </span>
            </div>
            <div className="flex items-center justify-between text-[11px] mb-1">
              <span className="inline-flex items-center gap-1 text-slate-400">
                <MemoryStick className="w-3 h-3 text-emerald-400" />
                RAM Free
              </span>
              <span className="font-mono text-slate-200">
                {formatMb(systemSpecs.availableMemoryMb)} / {formatMb(systemSpecs.totalMemoryMb)}
              </span>
            </div>
            <div className="h-1.5 w-full rounded-full bg-hyper-panel overflow-hidden">
              <div
                className="h-full rounded-full bg-gradient-to-r from-emerald-400 to-cyan-400 transition-all"
                style={{ width: `${ramUsedPct}%` }}
              />
            </div>
          </button>
        )}

        {/* Active Offline Account Switcher */}
        <div className="relative" ref={menuRef}>
          {accountMenuOpen && (
            <div className="absolute bottom-full left-0 right-0 mb-2 p-2.5 rounded-xl bg-hyper-panel border border-hyper-border shadow-2xl z-30">
              <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-400 px-1.5 mb-1.5">
                {t("accounts.offlineProfiles")}
              </div>
              <div className="max-h-40 overflow-y-auto space-y-1">
                {accounts.length === 0 ? (
                  <div className="text-xs text-slate-500 px-2 py-2">
                    {t("accounts.noOffline")}
                  </div>
                ) : (
                  accounts.map((acc) => {
                    const isSelected = activeAccount?.id === acc.id;
                    const accSkin = skinCache[acc.id];
                    return (
                      <button
                        key={acc.id}
                        onClick={() => {
                          onSwitchAccount(acc.id);
                          setAccountMenuOpen(false);
                        }}
                        className={`w-full flex items-center gap-2.5 px-2 py-1.5 rounded-lg text-left transition-colors ${
                          isSelected
                            ? "bg-hyper-accent/15 text-emerald-300"
                            : "hover:bg-hyper-surface text-slate-200"
                        }`}
                      >
                        <SkinPreview
                          username={acc.username}
                          skinDataUrl={accSkin}
                          model={acc.skinModel}
                          variant="head"
                          size={24}
                        />
                        <span className="text-xs font-medium truncate flex-1">{acc.username}</span>
                        {isSelected && <Check className="w-3.5 h-3.5 text-emerald-400 shrink-0" />}
                      </button>
                    );
                  })
                )}
              </div>

              <form onSubmit={handleQuickAdd} className="mt-2 pt-2 border-t border-hyper-border flex gap-1.5">
                <input
                  type="text"
                  value={quickUsername}
                  onChange={(e) => setQuickUsername(e.target.value)}
                  placeholder={t("accounts.newOfflineName")}
                  maxLength={16}
                  className="hc-input py-1.5 px-2 text-xs"
                />
                <button
                  type="submit"
                  disabled={creating || quickUsername.trim().length < 3}
                  className="hc-btn-primary px-2.5 py-1.5 text-xs shrink-0"
                  title={t("accounts.addOfflineAccount")}
                >
                  <Plus className="w-3.5 h-3.5" />
                </button>
              </form>
            </div>
          )}

          <button
            onClick={() => setAccountMenuOpen((v) => !v)}
            className="w-full flex items-center gap-2.5 p-2 rounded-xl bg-hyper-panel border border-hyper-border hover:border-hyper-accent/40 transition-all text-left"
          >
            <SkinPreview
              username={activeAccount?.username ?? "Player"}
              skinDataUrl={activeSkin}
              model={activeAccount?.skinModel}
              variant="head"
              size={32}
            />
            <div className="flex-1 min-w-0">
              <div className="text-xs font-semibold text-slate-100 truncate">
                {activeAccount ? activeAccount.username : "Select Account"}
              </div>
              <div className="text-[10px] text-emerald-400/90 font-medium truncate">
                {activeAccount ? "Offline Mode • Ready" : "Click to add profile"}
              </div>
            </div>
            <ChevronUp
              className={`w-4 h-4 text-slate-400 transition-transform ${
                accountMenuOpen ? "rotate-180" : ""
              }`}
            />
          </button>
        </div>
      </div>
    </aside>
  );
}
