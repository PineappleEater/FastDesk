import type { CSSProperties, ReactNode } from "react";
import type { Lang } from "../i18n";

/* The sample computer that every phone, tablet and screen on this page shows. */

type Props = { lang: Lang };
const pick = (lang: Lang) => (zh: string, en: string) => (lang === "zh" ? zh : en);

const Icon = ({ d }: { d: string }) => <svg viewBox="0 0 20 20"><path d={d} /></svg>;

export function Window({ title, dark, max, mac, style, className = "", children }: { title: string; dark?: boolean; max?: boolean; mac?: boolean; style?: CSSProperties; className?: string; children: ReactNode }) {
  return (
    <div className={`d-win ${dark ? "d-dark" : ""} ${max ? "d-max" : ""} ${mac ? "d-mac" : ""} ${className}`} style={style}>
      <div className="d-title">
        {mac ? <span className="lights"><i /><i /><i /></span> : null}
        <b>{title}</b>
        {mac ? null : <span><Icon d="M5 10h10" /><Icon d="M5.5 5.5h9v9h-9z" /><Icon d="M5 5l10 10M15 5L5 15" /></span>}
      </div>
      {children}
    </div>
  );
}

/** Start, files, browser, game, sheet and messages, as on the taskbar and in the dock. */
const APPS = [
  <><rect x="2" y="2" width="7" height="7" rx="1.5" fill="#d6402f" /><rect x="11" y="2" width="7" height="7" rx="1.5" fill="#f08a2c" /><rect x="2" y="11" width="7" height="7" rx="1.5" fill="#8a3aa5" /><rect x="11" y="11" width="7" height="7" rx="1.5" fill="#e9b73a" /></>,
  <path d="M2 5.5A1.5 1.5 0 013.5 4h4l2 2h7A1.5 1.5 0 0118 7.5v7a1.5 1.5 0 01-1.5 1.5h-13A1.5 1.5 0 012 14.5z" fill="#eeb040" />,
  <><circle cx="10" cy="10" r="8" fill="#3b6fd8" /><path d="M2 10h16M10 2c5 5 5 11 0 16M10 2c-5 5-5 11 0 16" stroke="#fff" fill="none" /></>,
  <><rect x="1.5" y="4" width="17" height="12.5" rx="5" fill="#2f7d5b" /><path d="M6.5 8v4.5M4.25 10.25h4.5" stroke="#fff" strokeWidth="1.5" /><circle cx="12.25" cy="11.75" r="1.15" fill="#fff" /><circle cx="14.75" cy="9" r="1.15" fill="#fff" /></>,
  <><rect x="3" y="2" width="14" height="16" rx="2" fill="#fff" stroke="#c9553f" /><path d="M6 7h8M6 10h8M6 13h5" stroke="#c9553f" /></>,
  <path d="M3 4h14v10H9l-4 3v-3H3z" fill="#3a9d6a" />,
];
export const AppIcon = ({ n }: { n: number }) => <svg viewBox="0 0 20 20">{APPS[n]}</svg>;

export function Taskbar({ lang, on }: Props & { on: number }) {
  return (
    <div className="d-bar">
      {APPS.map((_, i) => <i key={i} className={i === on ? "on" : ""}><AppIcon n={i} /></i>)}
      <time>21:40<br />{lang === "zh" ? "12月24日" : "24 Dec"}</time>
    </div>
  );
}

/** A travel page with pictures. `scroll` is in points of the page. */
export function Page({ lang, marked = 0, scroll = 0 }: Props & { marked?: number; scroll?: number }) {
  const t = pick(lang);
  return (
    <>
      <div className="d-url">←&nbsp; →<span>travel.example.com/{t("丹霞", "danxia")}</span></div>
      <div className="d-doc">
        <div className="d-page" style={{ transform: `translateY(${-scroll}px)` }}>
          <div className="d-photo top" />
          <h4>{t("张掖七彩丹霞", "The painted hills of Zhangye")}</h4>
          <small>{t("更新于 12 月 20 日", "Updated 20 December")}</small>
          <p>{t("彩色的砂岩和矿物层层堆积，随后被抬升，又经过风和雨水的雕刻，形成红、黄、白相间的山体。", "Layers of colored sandstone and minerals were lifted up, then carved by wind and rain into bands of red, yellow and white.")}</p>
          <h5>{t("最佳时间", "When to go")}</h5>
          <p><mark style={{ backgroundSize: `${marked * 100}% 100%` }}>{t("六月到九月最合适，雨后初晴和日落前后的颜色最鲜艳。", "June to September is best. Colors are strongest after rain and around sunset.")}</mark></p>
          <div className="d-photos"><div className="d-photo a" /><div className="d-photo b" /></div>
          <h5>{t("游览路线", "Getting around")}</h5>
          <p>{t("景区内有观光车，沿途停靠多个观景台。从停靠点步行到台顶，大约需要十到二十分钟。", "Shuttle buses stop at several viewing platforms. The walk up from each stop takes ten to twenty minutes.")}</p>
          <div className="d-photo c" />
          <h5>{t("拍摄建议", "Taking pictures")}</h5>
          <p>{t("使用偏振镜压低天空亮度，山体的条纹会更清晰。", "A polarizing filter darkens the sky and brings out the bands in the rock.")}</p>
          <h5>{t("随身物品", "What to bring")}</h5>
          <table><tbody>
            <tr><th>{t("物品", "Item")}</th><th>{t("用途", "Why")}</th></tr>
            <tr><td>{t("饮用水", "Water")}</td><td>{t("沿途补给较少", "Few shops on the way")}</td></tr>
            <tr><td>{t("防晒帽", "Hat")}</td><td>{t("观景台没有遮挡", "No shade on the platforms")}</td></tr>
            <tr><td>{t("外套", "Jacket")}</td><td>{t("日落后降温明显", "Cold after sunset")}</td></tr>
          </tbody></table>
          <div className="d-photo d" />
        </div>
      </div>
    </>
  );
}

export const Game = () => <div className="d-game" />;

const ROWS: [string, string, string, string][] = [
  ["服务器", "Server", "z", "1,280"], ["域名", "Domain", "c", "96"], ["设计", "Design", "l", "3,400"], ["差旅", "Travel", "z", "2,150"], ["图书", "Books", "l", "318"], ["线材", "Cables", "c", "74"], ["零食", "Snacks", "z", "186"], ["打印", "Printing", "l", "240"], ["房租", "Rent", "c", "6,500"],
  ["桌子", "Desk", "z", "899"], ["台灯", "Lamp", "l", "159"], ["摄像头", "Webcam", "c", "420"], ["纸张", "Paper", "l", "62"], ["快递", "Shipping", "z", "137"], ["维修", "Repairs", "c", "530"], ["培训", "Training", "l", "1,900"], ["咖啡", "Coffee", "z", "208"], ["清洁", "Cleaning", "c", "260"], ["水电", "Power", "l", "745"],
];

export function Sheet({ lang, filtered, pressed, scroll = 0, row }: Props & { filtered?: boolean; pressed?: boolean; scroll?: number; row?: number }) {
  const t = pick(lang);
  const people: Record<string, string> = { z: t("小周", "Zoe"), c: t("老陈", "Chen"), l: t("小林", "Lin") };
  const tools = ["M8 5L4 9l4 4M4 9h8a4 4 0 010 8h-2", "M12 5l4 4-4 4M16 9H8a4 4 0 000 8h2", "", "M6 4v12M6 4h5a3 3 0 010 6H6h6a3 3 0 010 6H6", "M11 4h4M5 16h4M12 4L8 16", "M4 5h12M4 10h8M4 15h12", "M4 5h12M8 10h8M4 15h12", "", "M4 4h12v12H4zM4 8h12M9 8v8", "M4 6h12l-5 6v4l-2 1v-5z", "M4 16V9M10 16V4M16 16v-5"];
  return (
    <>
      <div className="d-tools">{tools.map((d, i) => d ? <u key={i} className={i === 5 || (i === 9 && filtered) ? "on" : i === 9 && pressed ? "hit" : ""}><Icon d={d} /></u> : <s key={i} />)}</div>
      <div className="d-sheet">
        <div className="d-row head"><span>{t("项目", "Item")}</span><span>{t("负责", "Owner")}</span><span>{t("金额", "Amount")}</span></div>
        <div className="d-rows"><div className="d-page" style={{ transform: `translateY(${-scroll}px)` }}>{ROWS.map((r, i) => (
          <div key={r[1]} className={`d-row ${filtered && r[2] !== "z" ? "gone" : ""} ${row === i ? "picked" : ""}`}><span>{t(r[0], r[1])}</span><span>{people[r[2]]}</span><span>{r[3]}</span></div>
        ))}</div></div>
      </div>
    </>
  );
}

/** What a right click opens, in the points of the picture. */
export function Menu({ lang, x, y, on }: Props & { x: number; y: number; on: boolean }) {
  const t = pick(lang);
  return (
    <div className={`d-menu ${on ? "on" : ""}`} style={{ left: x, top: y }}>
      {[t("剪切", "Cut"), t("复制", "Copy"), t("粘贴", "Paste"), t("插入一行", "Insert row"), t("删除这一行", "Delete row")].map((item, i) => <p key={item} className={i === 3 ? "line" : ""}>{item}</p>)}
    </div>
  );
}

/** The whole desktop, 1280 × 800: a travel page on the left, a game on the right. `game` brings the game to the full screen. */
export function Desktop({ lang, scroll = 0, game, w = 1280, h = 800, children }: Props & { scroll?: number; game?: boolean; w?: number; h?: number; children?: ReactNode }) {
  const t = pick(lang);
  return (
    <div className="d-screen" style={{ width: w, height: h }}>
      <Window title={t("浏览器", "Browser")} style={{ left: "4%", top: "6%", width: "47%", height: "80%" }}><Page lang={lang} scroll={scroll} /></Window>
      <Window title="Veloren" dark className={`d-front ${game ? "full" : ""}`}><Game /></Window>
      <Taskbar lang={lang} on={game ? 3 : 2} />
      {children}
    </div>
  );
}

export const Cursor = ({ x, y, className = "" }: { x: number; y: number; className?: string }) => (
  <svg className={`d-cursor ${className}`} viewBox="0 0 20 24" style={{ translate: `${x}px ${y}px` }}><path d="M2 1.5v17l4.5-4 3 7 3.5-1.5-3-6.8h6z" /></svg>
);
