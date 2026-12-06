"use client";

import { useState } from "react";

/** The one-line CLI installer, with a copy button. Script: public/install.sh. */
export const installCommand = "curl -fsSL https://orcyn.xyz/install.sh | sh";

export default function InstallCommand() {
  const [copied, setCopied] = useState(false);

  async function copy() {
    try {
      await navigator.clipboard.writeText(installCommand);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      // Clipboard blocked (e.g. insecure context): the text is still selectable.
    }
  }

  return (
    <div className="mt-6">
      <p className="mb-2 text-[13px] uppercase tracking-[0.01em] text-muted-fg">Install the CLI · macOS &amp; Linux</p>
      <div className="flex items-stretch bg-night text-white">
        <code className="min-w-0 flex-1 overflow-x-auto whitespace-nowrap px-4 py-3 font-mono text-[13px] sm:text-sm">
          <span className="select-none text-pink">$ </span>
          {installCommand}
        </code>
        <button
          type="button"
          onClick={copy}
          className="min-h-11 shrink-0 border-l border-white/15 px-4 font-mono text-xs uppercase text-subtle transition-colors hover:text-white focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-sky"
          aria-label="Copy install command"
        >
          <span aria-live="polite">{copied ? "Copied" : "Copy"}</span>
        </button>
      </div>
    </div>
  );
}
