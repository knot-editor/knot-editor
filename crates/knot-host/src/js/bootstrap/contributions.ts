import { bufferHandles } from "./buffers.js";
import {
  arrayItems, byteRange, expectRecord, fontFace, isNonNegativeInteger, isObject, string, styledText, token,
  validateJsonValue,
} from "./values.js";

function decoration(value: unknown) {
  if (value == null) return null;
  expectRecord(value, "decoration must be an object");
  const style = token(value.style, ["background", "line", "underline", "wavy", "text"]);
  if (style === null) throw new TypeError("decoration needs a style");
  return { color: string(value.color, "decoration color must be text"), style, ...fontFace(value, "decoration") };
}
function gutterMark(value: unknown) {
  if (value == null) return null;
  expectRecord(value, "gutter must be an object");
  const style = token(value.style, ["dot", "bar", "deletion"]);
  if (style === null) throw new TypeError("gutter needs a style");
  if (value.hover != null && (typeof value.hover !== "string" || value.hover === "")) {
    throw new TypeError("gutter hover must be non-empty text");
  }
  return { color: string(value.color, "gutter color must be text"), style, hover: value.hover ?? null };
}
export function contributionCommand(value: unknown) {
  if (value == null) return null;
  if (typeof value === "string") return { name: value, arguments: {} };
  expectRecord(value, "contribution command must be a name or { name, arguments }");
  const arguments_ = value.arguments === undefined ? {} : validateJsonValue(value.arguments);
  if (arguments_ === null || typeof arguments_ !== "object" || Array.isArray(arguments_)) {
    throw new TypeError("contribution command arguments must be an object");
  }
  return { name: string(value.name, "contribution command name must be text"), arguments: arguments_ };
}
function virtualText(value: unknown) {
  if (value == null) return null;
  expectRecord(value, "virtual text must be an object");
  const text = styledText(value.text, "virtual text");
  const joined = typeof text === "string" ? text : text.map((piece) => piece.text).join("");
  if (joined === "" || /[\r\n]/.test(joined)) throw new TypeError("virtual text must be nonempty and on one line");
  const placement = token(value.placement, ["before", "after", "endOfLine", "rightAligned"]);
  if (placement === null) {
    throw new TypeError('virtual text placement must be "before", "after", "endOfLine", or "rightAligned"');
  }
  if (value.hover != null && (typeof value.hover !== "string" || value.hover === "")) {
    throw new TypeError("virtual text hover must be non-empty text");
  }
  return { text, placement, hover: value.hover ?? null };
}
export function contribution(value: unknown) {
  expectRecord(value, "contribution must be an object");
  return {
    range: byteRange(value.range),
    decoration: decoration(value.decoration),
    gutter: gutterMark(value.gutter),
    command: contributionCommand(value.command),
    change: token(value.change, ["added", "modified", "removed"]),
    virtualText: virtualText(value.virtualText),
  };
}
export function viewDecoration(value: unknown) {
  expectRecord(value, "view decoration must be an object");
  const painted = decoration(value.decoration);
  const mark = gutterMark(value.gutter);
  const text = virtualText(value.virtualText);
  if (painted === null && mark === null && text === null) {
    throw new TypeError("view decoration needs a decoration, a gutter mark, or virtual text");
  }
  return { range: byteRange(value.range), decoration: painted, gutter: mark, command: null, virtualText: text };
}
export function blockRows(value: unknown) {
  expectRecord(value, "block rows must be an object");
  const source = isObject(value.source) ? bufferHandles.get(value.source) : undefined;
  if (source === undefined) throw new TypeError("block rows source must be a buffer");
  expectRecord(value.lines, "block rows lines must be an object");
  const { start, end } = value.lines;
  if (!isNonNegativeInteger(value.line)) throw new TypeError("block rows line must be a non-negative safe integer");
  if (!isNonNegativeInteger(start) || !isNonNegativeInteger(end)) {
    throw new TypeError("block rows lines must be non-negative safe integers");
  }
  if (start > end) throw new RangeError("block rows lines must not end before they start");
  const color = value.color == null ? null : string(value.color, "block rows color must be text");
  const highlights = value.highlights == null ? [] : arrayItems(value.highlights, (item) => {
    expectRecord(item, "block rows highlight must be an object");
    return { range: byteRange(item.range), color: string(item.color, "block rows highlight color must be text") };
  });
  return { line: value.line, source, start, end, color, highlights };
}
export function annotation(value: unknown) {
  expectRecord(value, "annotation must be an object");
  expectRecord(value.lines, "annotation lines must be an object");
  const { start, end } = value.lines;
  if (!isNonNegativeInteger(start) || !isNonNegativeInteger(end)) {
    throw new TypeError("annotation lines must be non-negative safe integers");
  }
  if (start >= end) throw new RangeError("annotation lines must not be empty");
  const text = string(value.text, "annotation text must be text");
  if (/[\r\n]/.test(text)) throw new TypeError("annotation text must be on one line");
  if (value.hover != null && (typeof value.hover !== "string" || value.hover === "")) {
    throw new TypeError("annotation hover must be non-empty text");
  }
  return {
    start,
    end,
    text,
    color: value.color == null ? null : string(value.color, "annotation color must be text"),
    background: value.background == null ? null : string(value.background, "annotation background must be text"),
    hover: value.hover ?? null,
    command: contributionCommand(value.command),
  };
}
