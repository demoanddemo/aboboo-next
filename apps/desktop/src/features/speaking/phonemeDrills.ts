export interface PhonemeDrillInfo {
  symbol: string;
  tipZh: string;
  pairs: readonly [string, string][];
}

const DRILL_MAP: Record<string, PhonemeDrillInfo> = {
  "θ": {
    symbol: "θ",
    tipZh: "舌尖轻抵上下门牙之间，送气不震动声带（切忌发成 /s/）。",
    pairs: [
      ["think", "sink"],
      ["thank", "tank"],
      ["bath", "bus"],
    ],
  },
  "ʃ": {
    symbol: "ʃ",
    tipZh: "双唇微向前撅圆，舌面抬向硬腭后部送气（类似轻声“嘘”）。",
    pairs: [
      ["she", "see"],
      ["ship", "sip"],
      ["wash", "watch"],
    ],
  },
  "tʃ": {
    symbol: "tʃ",
    tipZh: "舌尖抵上齿龈先阻气再爆破成 /ʃ/，双唇略突出。",
    pairs: [
      ["cheap", "sheep"],
      ["chair", "share"],
      ["catch", "cash"],
    ],
  },
  "ŋ": {
    symbol: "ŋ",
    tipZh: "舌后根抬起抵住软腭，气流从鼻腔流出（类似中文后鼻音 -ng）。",
    pairs: [
      ["thing", "thin"],
      ["sing", "sin"],
      ["wing", "win"],
    ],
  },
  "ɪ": {
    symbol: "ɪ",
    tipZh: "短促放松的 /i/，口型比 /iː/ 略大且舌位稍低，不要拖长。",
    pairs: [
      ["ship", "sheep"],
      ["live", "leave"],
      ["bit", "beat"],
    ],
  },
  "iː": {
    symbol: "iː",
    tipZh: "嘴角向两侧拉开微笑，舌前部紧贴硬腭，发清晰饱满长音。",
    pairs: [
      ["sheep", "ship"],
      ["seat", "sit"],
      ["feel", "fill"],
    ],
  },
  "æ": {
    symbol: "æ",
    tipZh: "嘴巴张大到可竖放两指，舌尖抵下齿背，梅花音饱满短促。",
    pairs: [
      ["bad", "bed"],
      ["man", "men"],
      ["pan", "pen"],
    ],
  },
  e: {
    symbol: "e",
    tipZh: "口型自然半张（比 /æ/ 明显小），舌前部微抬，短促清晰。",
    pairs: [
      ["bed", "bad"],
      ["said", "sad"],
      ["pen", "pan"],
    ],
  },
  "ɒ": {
    symbol: "ɒ",
    tipZh: "下巴自然放低，双唇微圆放松，发短促圆润的后元音。",
    pairs: [
      ["hot", "hat"],
      ["cot", "cut"],
      ["lock", "luck"],
    ],
  },
  "ʌ": {
    symbol: "ʌ",
    tipZh: "嘴巴自然放松微张，舌中部略低，短促有力（类似轻短“阿”）。",
    pairs: [
      ["cup", "cap"],
      ["luck", "lock"],
      ["but", "bat"],
    ],
  },
  "uː": {
    symbol: "uː",
    tipZh: "双唇收圆向前突出，舌后部高抬，发饱满长音。",
    pairs: [
      ["fool", "full"],
      ["pool", "pull"],
      ["food", "foot"],
    ],
  },
  "ɜːr": {
    symbol: "ɜːr",
    tipZh: "双唇微展，舌尖轻卷向硬腭中央但不接触上腭，保持卷舌共鸣。",
    pairs: [
      ["bird", "bed"],
      ["work", "walk"],
      ["turn", "ten"],
    ],
  },
  r: {
    symbol: "r",
    tipZh: "舌尖向上向后轻卷，不触碰上齿龈，双唇略收圆。",
    pairs: [
      ["right", "light"],
      ["read", "lead"],
      ["berry", "belly"],
    ],
  },
  l: {
    symbol: "l",
    tipZh: "清晰 /l/ 舌尖抵上齿龈；词尾模糊 /l/（dark L）需保持舌后部抬起。",
    pairs: [
      ["light", "right"],
      ["play", "pray"],
      ["feel", "fear"],
    ],
  },
  v: {
    symbol: "v",
    tipZh: "上门牙轻咬下唇内侧并震动声带（切忌发成双唇音 /w/）。",
    pairs: [
      ["very", "wary"],
      ["vine", "wine"],
      ["vest", "west"],
    ],
  },
  f: {
    symbol: "f",
    tipZh: "上门牙轻触下唇送气，声带不震动。",
    pairs: [
      ["fan", "van"],
      ["fine", "vine"],
      ["leaf", "leave"],
    ],
  },
  "dʒ": {
    symbol: "dʒ",
    tipZh: "浊化破擦音，口型同 /tʃ/ 但发声时声带充分震动。",
    pairs: [
      ["joke", "choke"],
      ["gin", "chin"],
      ["badge", "batch"],
    ],
  },
};

export function lookupPhonemeDrill(phoneme: string): PhonemeDrillInfo {
  const key = phoneme.trim();
  const hit = DRILL_MAP[key];
  if (hit !== undefined) return hit;
  return {
    symbol: key,
    tipZh: `注意音素 /${key}/ 的口型饱满度与送气清晰度，先慢速跟读原音再提速。`,
    pairs: [
      ["ship", "sheep"],
      ["think", "sink"],
    ],
  };
}
