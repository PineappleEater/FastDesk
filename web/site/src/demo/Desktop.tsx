import type { CSSProperties, ReactNode } from "react";
import type { Lang } from "../i18n";

/* The sample computer that every phone, tablet and screen on this page shows. */

type Props = { lang: Lang };
const pick = (lang: Lang) => (zh: string, en: string) => (lang === "zh" ? zh : en);

const Icon = ({ d }: { d: string }) => <svg viewBox="0 0 20 20"><path d={d} /></svg>;

export function Window({ title, dark, max, style, className = "", children }: { title: string; dark?: boolean; max?: boolean; style?: CSSProperties; className?: string; children: ReactNode }) {
  return (
    <div className={`d-win ${dark ? "d-dark" : ""} ${max ? "d-max" : ""} ${className}`} style={style}>
      <div className="d-title">
        <b>{title}</b>
        <span><Icon d="M5 10h10" /><Icon d="M5.5 5.5h9v9h-9z" /><Icon d="M5 5l10 10M15 5L5 15" /></span>
      </div>
      {children}
    </div>
  );
}

export function Taskbar({ lang, on }: Props & { on: number }) {
  return (
    <div className="d-bar">
      {[
        <><rect x="2" y="2" width="7" height="7" rx="1.5" fill="#d6402f" /><rect x="11" y="2" width="7" height="7" rx="1.5" fill="#f08a2c" /><rect x="2" y="11" width="7" height="7" rx="1.5" fill="#8a3aa5" /><rect x="11" y="11" width="7" height="7" rx="1.5" fill="#e9b73a" /></>,
        <path d="M2 5.5A1.5 1.5 0 013.5 4h4l2 2h7A1.5 1.5 0 0118 7.5v7a1.5 1.5 0 01-1.5 1.5h-13A1.5 1.5 0 012 14.5z" fill="#eeb040" />,
        <><circle cx="10" cy="10" r="8" fill="#3b6fd8" /><path d="M2 10h16M10 2c5 5 5 11 0 16M10 2c-5 5-5 11 0 16" stroke="#fff" fill="none" /></>,
        <><rect x="2" y="3" width="16" height="14" rx="2.5" fill="#26222d" /><path d="M5.5 7.5L8.5 10l-3 2.5M10 13h4" stroke="#fff" strokeWidth="1.5" fill="none" /></>,
        <><rect x="3" y="2" width="14" height="16" rx="2" fill="#fff" stroke="#c9553f" /><path d="M6 7h8M6 10h8M6 13h5" stroke="#c9553f" /></>,
        <path d="M3 4h14v10H9l-4 3v-3H3z" fill="#3a9d6a" />,
      ].map((icon, i) => <i key={i} className={i === on ? "on" : ""}><svg viewBox="0 0 20 20">{icon}</svg></i>)}
      <time>21:40<br />{lang === "zh" ? "12月24日" : "24 Dec"}</time>
    </div>
  );
}

/** 0 asked · 1 changing files · 2 testing · 3 waiting for an answer · 4 answer pressed · 5 committed */
export function Terminal({ lang, stage }: Props & { stage: number }) {
  const t = pick(lang);
  const files = [["export/pdf.py", "+4 −2"], ["export/csv.py", "+3 −3"], ["tests/test_time.py", "+18"]];
  return (
    <div className="d-term">
      <p className="c">~/projects/report</p>
      <p><i className="v">›</i> {t("导出报告时，日期改成本地时间", "Use local time for dates in the exported report")}</p>
      <div className={`d-step ${stage >= 1 ? "in" : ""}`}>
        <p><i className={stage >= 2 ? "g" : "g busy"}>●</i> {stage >= 2 ? t("改好了，一共 3 处", "Done, 3 places changed") : t("正在修改…", "Making changes…")}</p>
        {files.map(([name, change], i) => <p key={name} className={`c file ${stage >= 1 ? "in" : ""}`} style={{ transitionDelay: `${stage === 1 ? 350 + i * 420 : 0}ms` }}><span>{name}</span>{change}</p>)}
      </div>
      <div className={`d-step ${stage >= 2 ? "in" : ""}`}>
        <p><i className={stage >= 3 ? "g" : "g busy"}>●</i> {stage >= 3 ? t("测试 42 项全部通过", "All 42 tests pass") : t("正在运行测试…", "Running the tests…")}</p>
      </div>
      <div className={`d-step ${stage >= 3 ? "in" : ""}`}>
        <p><i className="a">?</i> {t("要提交这些改动吗？", "Commit these changes?")}</p>
        {stage < 5 ? (
          <div className="d-options">
            <p className={`s ${stage === 4 ? "hit" : ""}`}>1. {t("提交", "Yes, commit")}</p>
            <p>2. {t("先看改动", "Show the diff first")}</p>
            <p>3. {t("不提交，再改一下", "No, change something")}</p>
          </div>
        ) : (
          <div className="d-done">
            <p className="c">  {t("提交", "Yes, commit")}</p>
            <p><i className="g">●</i> {t("已提交，3 个文件", "Committed, 3 files")} <span className="c">a41f9c2</span></p>
            <p><i className="v">›</i> <span className="d-caret" /></p>
          </div>
        )}
      </div>
    </div>
  );
}

export function Handbook({ lang, marked = 0, scroll = 0 }: Props & { marked?: number; scroll?: number }) {
  const t = pick(lang);
  return (
    <>
      <div className="d-url">←&nbsp; →<span>docs.example.com/{t("手册", "handbook")}</span></div>
      <div className="d-doc">
        <div className="d-page" style={{ transform: `translateY(${-scroll}px)` }}>
          <h4>{t("周末值班安排", "Weekend on-call guide")}</h4>
          <small>{t("更新于 12 月 20 日", "Updated 20 December")}</small>
          <p>{t("周末值班的人负责看告警、回复用户，处理不了的再联系对应的同事。", "Whoever is on call watches the alerts, answers users and brings in a colleague when needed.")}</p>
          <h5>{t("交接", "Handover")}</h5>
          <p><mark style={{ backgroundSize: `${marked * 100}% 100%` }}>{t("周五下午五点前，把没处理完的事情写进交接表，附上链接和目前的进展。", "By 5 pm on Friday, write down what is still open, with links and where it stands.")}</mark></p>
          <h5>{t("先看哪里", "Where to look first")}</h5>
          <p>{t("打开状态页，确认所有服务都是绿色。如果有黄色，先看最近一次发布的时间。", "Open the status page and check that every service is green. If one is yellow, look at the time of the last release.")}</p>
          <p>{t("再看一眼磁盘和备份。备份应该在凌晨三点前完成，没有完成就手动运行一次。", "Then check disks and backups. Backups finish before 3 am. If one did not, run it by hand.")}</p>
          <h5>{t("什么时候叫人", "When to call someone")}</h5>
          <p>{t("用户无法登录、付款失败，或者数据对不上，马上打电话，不用等到周一。", "If users cannot sign in, payments fail or data does not match, call right away. Do not wait for Monday.")}</p>
          <p>{t("其他问题先记下来，写清楚怎么复现。", "Write everything else down, with the steps to reproduce it.")}</p>
          <h5>{t("联系方式", "Contacts")}</h5>
          <table><tbody>
            <tr><th>{t("方向", "Area")}</th><th>{t("负责人", "Person")}</th></tr>
            <tr><td>{t("网站", "Website")}</td><td>{t("小周", "Zoe")}</td></tr>
            <tr><td>{t("支付", "Payments")}</td><td>{t("老陈", "Chen")}</td></tr>
            <tr><td>{t("数据", "Data")}</td><td>{t("小林", "Lin")}</td></tr>
          </tbody></table>
          <h5>{t("周一早上", "On Monday morning")}</h5>
          <p>{t("把周末发生的事按时间写成一页，发到群里。处理了一半的，写清楚停在哪一步。", "Put what happened on one page, in order, and post it. For anything half done, write where it stopped.")}</p>
        </div>
      </div>
    </>
  );
}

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

export function Chat({ lang, text, sent }: Props & { text: string; sent: string }) {
  const t = pick(lang);
  return (
    <div className="d-chat">
      <div className="d-msgs">
        <p>{t("明天的会改到几点？", "What time is the meeting tomorrow?")}</p>
        <p className="me">{t("我看一下日历", "Let me check the calendar")}</p>
        <p>{t("会议室要提前订", "The room has to be booked")}</p>
        <p>{t("下午三点以后都可以", "Any time after 3 works")}</p>
        {sent ? <p className="me new">{sent}</p> : null}
      </div>
      <div className="d-input">{text}<span className="d-caret" /></div>
    </div>
  );
}

/** The whole desktop, 1280 × 800: the guide on the left, the terminal on the right. */
export function Desktop({ lang, stage, w = 1280, h = 800, shift = [0, 0], children }: Props & { stage: number; w?: number; h?: number; shift?: [number, number]; children?: ReactNode }) {
  const t = pick(lang);
  return (
    <div className="d-screen" style={{ width: w, height: h }}>
      <Window title={t("浏览器", "Browser")} style={{ left: "4.5%", top: "7%", width: "50%", height: "74%" }}><Handbook lang={lang} /></Window>
      <Window title={t("终端", "Terminal")} dark className="d-front" style={{ right: "5%", top: "15%", width: "45%", height: "68%", translate: `${shift[0]}px ${shift[1]}px` }}><Terminal lang={lang} stage={stage} /></Window>
      <Taskbar lang={lang} on={3} />
      {children}
    </div>
  );
}

export const Cursor = ({ x, y, className = "" }: { x: number; y: number; className?: string }) => (
  <svg className={`d-cursor ${className}`} viewBox="0 0 20 24" style={{ translate: `${x}px ${y}px` }}><path d="M2 1.5v17l4.5-4 3 7 3.5-1.5-3-6.8h6z" /></svg>
);
