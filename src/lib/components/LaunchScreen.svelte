<script lang="ts">
  import { msg } from "../i18n/desktop.js";
  import { MediaQuery } from "svelte/reactivity";
  import { cubicInOut } from "svelte/easing";
  import { fade } from "svelte/transition";
  import icon from "../assets/app-icon.png";

  const reduced = new MediaQuery("(prefers-reduced-motion: reduce)");

  // 曲线只生成一次。两层在合成时缓慢错位，读盘期间不靠逐帧脚本更新路径。
  const contours = Array.from({ length: 18 }, (_, i) => {
    const t = i / 17;
    return {
      front: "M-20 " + (152 + 90 * t) +
        " C230 " + (-56 + 250 * t) + " 414 " + (280 - 124 * t) + " 739 " + (207 - 7 * t) +
        " S1180 " + (4 + 230 * t) + " 1460 " + (160 + 82 * t),
      back: "M-20 " + (182 - 98 * t) +
        " C308 " + (321 - 100 * t) + " 492 " + (104 + 58 * t) + " 728 " + (169 + 38 * t) +
        " S1166 " + (291 - 62 * t) + " 1460 " + (46 + 156 * t),
    };
  });
</script>

<div class="launch" role="status" out:fade={{ duration: reduced.current ? 0 : 210, easing: cubicInOut }}>
  <div class="sea" aria-hidden="true">
    <svg viewBox="0 0 1440 320" preserveAspectRatio="none">
      {#each contours as curve}<path d={curve.back} />{/each}
    </svg>
    <svg viewBox="0 0 1440 320" preserveAspectRatio="none">
      {#each contours as curve}<path d={curve.front} />{/each}
    </svg>
  </div>
  <div class="identity">
    <div class="brand"><img src={icon} alt="" width="60" height="60" />Tide</div>
    <div class="tagline">{msg("看清每个 Agent 的用量与费用")}</div>
    <div class="caption">
      <span class="flow" aria-hidden="true"></span>
      {msg("正在整理本地会话")}
    </div>
  </div>
</div>

<style>
  .launch {
    position: fixed;
    inset: 0;
    z-index: 100;
    isolation: isolate;
    overflow: hidden;
    pointer-events: none;
    background: radial-gradient(ellipse at 50% 42%, var(--surface), transparent 79%), var(--bg);
    color: var(--tide-ink);
  }

  .identity {
    position: absolute;
    top: 44%;
    left: 50%;
    transform: translate(-50%, -50%);
    text-align: center;
    white-space: nowrap;
  }

  .brand {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 13px;
    font: italic 720 48px/1 var(--font-ui);
    letter-spacing: -.055em;
  }
  img {
    display: block;
    border-radius: 26%;
    box-shadow: 0 2px 3px #1428490a, 0 9px 24px #14284910;
  }
  .tagline {
    margin-top: 15px;
    font-size: 15px;
    font-weight: 500;
    line-height: 22px;
    letter-spacing: .025em;
    color: var(--t2);
  }
  .caption {
    font-size: 12px;
    font-weight: 450;
    color: var(--t3);
    line-height: 20px;
    letter-spacing: .04em;
  }
  .flow {
    display: block;
    margin: 21px auto 10px;
    background: color-mix(in srgb, var(--tide) 13%, transparent);
    width: 156px;
    height: 3px;
    border-radius: 3px;
    overflow: hidden;
  }
  .flow::before {
    content: "";
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--tide);
    opacity: .78;
  }

  .sea {
    position: absolute;
    inset: 43% 0 auto;
    height: clamp(238px, 43vh, 540px);
    color: var(--tide);
  }
  .sea svg {
    position: absolute;
    inset: 0 auto auto -10%;
    width: 120%;
    height: 100%;
    fill: none;
    stroke: currentColor;
    stroke-width: .9;
    opacity: .13;
  }
  .sea svg + svg { opacity: .24; }
  path { vector-effect: non-scaling-stroke; }

  @media (prefers-reduced-motion: no-preference) {
    .launch { will-change: opacity; }
    .brand { animation: arrive 380ms cubic-bezier(.18, .72, .22, 1) both; }
    .tagline { animation: appear 250ms ease-out 55ms both; }
    .caption { animation: appear 230ms ease-out 120ms both; }
    .flow::before { width: 32%; animation: glide 1.12s ease-in -.16s alternate infinite; }
    .sea svg { animation: ebb 6.4s ease-in-out -2.4s alternate infinite; }
    .sea svg + svg { animation: ebb 5.2s ease-in-out -2.1s alternate-reverse infinite; }
  }

  @keyframes arrive {
    from { opacity: .65; transform: translateY(6px) scale(.97); }
  }
  @keyframes appear { from { opacity: 0; transform: translateY(3px); } }
  @keyframes glide {
    from { transform: translateX(-18%) scaleX(.64); }
    50% { transform: translateX(106.25%) scaleX(1.15); animation-timing-function: ease-out; }
    to { transform: translateX(230.5%) scaleX(.64); }
  }
  @keyframes ebb {
    from { transform: translate(-7%, -4%); }
    to { transform: translate(7%, 4%); }
  }
</style>
