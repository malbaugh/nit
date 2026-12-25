import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import icon from "../../assets/icon.svg";
import { pageReview } from "../../platform/api";
import { waitingQuery } from "../../platform/query";
import { useStore } from "../../platform/state";
import { Tooltip } from "../../ui/Tooltip";
import { ownerAvatar } from "./owner";

/**
 * nit's logo, at the head of the page: the way back to every review. In a pull request's review it
 * shows the picture of the organisation (or person) it belongs to, so a window says whose code it
 * is; nit's own icon shows where there is none. Until it is known which of the two it is, and the
 * picture is in, their place is grey: one never replaces the other. It counts the pull
 * requests that wait for you there (asking for your review, or changed since it), so one that
 * arrives while you are in a review is seen from it. The one this review is for isn't counted.
 */
export function HomeLink() {
  // Compared with another base, this page is another review of the same pull request.
  const url = useStore((s) => (s.github?.status === "ready" ? s.github.pr.url : null));
  const waiting = useQuery(waitingQuery).data;
  const elsewhere = [...(waiting?.pullRequests ?? []), ...(waiting?.changed ?? [])].filter(
    (pr) => pr.review !== pageReview && pr.url !== url,
  );
  const count = elsewhere.length;
  const label = count ? `All reviews · ${count} waiting for you` : "All reviews";
  const isAwaited = useStore((s) => !s.github && (!s.data || !!s.data.web?.pr));
  const avatar = ownerAvatar(url);
  // The one you last saw here is in the browser's cache.
  const [loaded, setLoaded] = useState(() => (isAwaited ? null : avatar));
  const [failed, setFailed] = useState<string | null>(null);
  const isOwned = avatar !== null && avatar !== failed;
  return (
    <Tooltip label={label}>
      <a
        href="/"
        aria-label={label}
        className="relative flex size-7 shrink-0 items-center justify-center rounded-control hover:bg-hover active:scale-97"
      >
        {isOwned ? (
          <img
            key={avatar}
            src={avatar}
            alt=""
            width={20}
            height={20}
            decoding="sync"
            data-owner=""
            onLoad={() => setLoaded(avatar)}
            onError={() => setFailed(avatar)}
            className={`size-5 rounded-chip ring-1 ring-line ${loaded === avatar ? "" : "bg-selected"}`}
          />
        ) : isAwaited ? (
          <span className="size-5 rounded-chip bg-selected" />
        ) : (
          <img src={icon} alt="" width={20} height={20} decoding="sync" className="size-5" />
        )}
        {count ? (
          <span className="absolute -top-0.5 -right-0.5 flex h-3.5 min-w-3.5 items-center justify-center rounded-chip bg-accent-solid px-0.5 font-mono text-micro font-medium text-on-accent">
            {count}
          </span>
        ) : null}
      </a>
    </Tooltip>
  );
}
