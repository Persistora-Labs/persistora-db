import { useState } from "react";
import { Button, Input } from "./ui";

/** A newly issued key, shown exactly once. */
export function OneTimeKey({ apiKey, onDone }: { apiKey: string; onDone: () => void }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="space-y-3" data-testid="one-time-key">
      <p className="rounded-md bg-amber-50 p-3 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-100">
        Copy this key now and hand it to the agent through your secret manager. It is not stored anywhere in Studio and cannot be shown again.
      </p>
      <Input readOnly value={apiKey} aria-label="New API key" className="font-mono" onFocus={(e) => e.currentTarget.select()} />
      <div className="flex justify-end gap-2">
        <Button
          onClick={() => {
            void navigator.clipboard?.writeText(apiKey).then(() => setCopied(true));
          }}
        >
          {copied ? "Copied" : "Copy"}
        </Button>
        <Button variant="primary" onClick={onDone}>
          Done
        </Button>
      </div>
    </div>
  );
}
