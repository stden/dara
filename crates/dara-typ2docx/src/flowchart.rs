//! Блок-схемы как нативные шейпы DrawingML.
//!
//! Из чего собрана связь Typst → IR → DOCX:
//! 1. На стороне Typst автор вызывает `#блок-схема(узлы: (...), связи: (...))`
//!    из `lib/блок-схема.typ`. Функция возвращает `metadata((...))` —
//!    невидимый при рендеринге в PDF, но видимый walker'у `MetadataElem`.
//! 2. [`flowchart_from_metadata_value`] ловит словарь с `kind: "блок-схема"`
//!    и превращает его в [`FlowchartSpec`]. Здесь же действуют дефолты
//!    (клетка 4×1.6 см, размеры узлов 1×1, без подписи на ребре).
//! 3. [`emit_flowchart_paragraph`] эмитирует `<w:p>` с `<w:drawing>`-группой:
//!    каждый узел → `<wps:wsp>` с пресет-геометрией (rect/diamond/ellipse/...);
//!    каждая связь → `<wps:wsp>` с `straightConnector1` и `tailEnd` стрелкой.
//!
//! Почему не SmartArt и не Office Connectors
//! ----------------------------------------
//! SmartArt требует пакет `diagrams/`, не везде корректно открывается в
//! LibreOffice/Pages. Wordprocessing Shapes (`wps:wsp`) — простая
//! DrawingML-разметка, поддерживается всеми разумными OOXML-читалками и
//! не требует отдельных частей пакета. Connector-shape (`a:cxnSp`) даёт
//! «правильную» привязку к узлам, но в `wp:inline` оно ломает Word 2016;
//! поэтому соединительные стрелки рисуем тем же `wps:wsp` с
//! `prstGeom prst="straightConnector1"`.
//!
//! Координаты — почему ручные, а не авто-лайаут
//! ------------------------------------------
//! Автору ВКР важно, чтобы блок-схема выглядела одинаково в PDF (через
//! `cetz`) и в DOCX (через этот модуль). Любая авто-раскладка делает их
//! несинхронными. Решение: автор указывает (col, row) в клетках,
//! а оба эмиттера трактуют их одинаково. KISS из CLAUDE.md.

use std::fmt::Write as _;

use typst::foundations::{Dict, Value};

use crate::ir::{FlowchartEdge, FlowchartNode, FlowchartShape, FlowchartSpec};

/// 1 см в EMU (Office English Metric Units): 1 cm = 360 000 EMU.
const EMU_PER_CM: i64 = 360_000;

const DEFAULT_CELL_W_CM: f64 = 4.0;
const DEFAULT_CELL_H_CM: f64 = 1.6;
const DEFAULT_NODE_W_CELLS: f64 = 1.0;
const DEFAULT_NODE_H_CELLS: f64 = 1.0;

/// Толщина рамки шейпа, EMU (≈ 1 pt = 12 700 EMU).
const LINE_WIDTH_EMU: i64 = 9_525; // 0.75 pt
/// Внутренний отступ текстового тела шейпа, EMU.
const TXBX_INSET_EMU: i64 = 36_000; // 0.1 см

/// Маркер `metadata`-словаря, по которому walker распознаёт нашу DSL.
pub const KIND_FLOWCHART: &str = "блок-схема";

// ─── Парсинг Typst Value → FlowchartSpec ─────────────────────────────────────

/// Пробует распознать Typst-`metadata(value)` как описание блок-схемы.
/// Возвращает `None`, если значение — не словарь, либо `kind` не наш.
pub fn flowchart_from_metadata_value(value: &Value) -> Option<FlowchartSpec> {
    let Value::Dict(dict) = value else {
        return None;
    };
    let kind = dict_get_str(dict, "kind")?;
    if kind != KIND_FLOWCHART {
        return None;
    }

    let nodes_value = dict_get(dict, "узлы")
        .or_else(|| dict_get(dict, "nodes"))
        .cloned()?;
    let edges_value = dict_get(dict, "связи")
        .or_else(|| dict_get(dict, "edges"))
        .cloned()
        .unwrap_or(Value::Array(Default::default()));

    let nodes = parse_nodes(&nodes_value)?;
    let edges = parse_edges(&edges_value);

    let cell_w_cm = dict_get_f64(dict, "клетка-ш")
        .or_else(|| dict_get_f64(dict, "cell-w"))
        .unwrap_or(DEFAULT_CELL_W_CM);
    let cell_h_cm = dict_get_f64(dict, "клетка-в")
        .or_else(|| dict_get_f64(dict, "cell-h"))
        .unwrap_or(DEFAULT_CELL_H_CM);

    Some(FlowchartSpec {
        nodes,
        edges,
        cell_w_cm,
        cell_h_cm,
    })
}

fn parse_nodes(value: &Value) -> Option<Vec<FlowchartNode>> {
    let arr = match value {
        Value::Array(a) => a,
        _ => return None,
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr.iter() {
        let Value::Dict(dict) = item else { continue };
        let id = dict_get_str(dict, "id")?;
        let label = dict_get_str(dict, "подпись")
            .or_else(|| dict_get_str(dict, "label"))
            .unwrap_or_default();
        let shape_name = dict_get_str(dict, "форма")
            .or_else(|| dict_get_str(dict, "shape"))
            .unwrap_or_else(|| "rect".to_string());
        let shape = FlowchartShape::parse_alias(&shape_name).unwrap_or(FlowchartShape::Rect);
        let col = dict_get_f64(dict, "колонка")
            .or_else(|| dict_get_f64(dict, "col"))
            .or_else(|| dict_get_f64(dict, "x"))
            .unwrap_or(0.0);
        let row = dict_get_f64(dict, "строка")
            .or_else(|| dict_get_f64(dict, "row"))
            .or_else(|| dict_get_f64(dict, "y"))
            .unwrap_or(0.0);
        let w = dict_get_f64(dict, "ш")
            .or_else(|| dict_get_f64(dict, "w"))
            .unwrap_or(DEFAULT_NODE_W_CELLS);
        let h = dict_get_f64(dict, "в")
            .or_else(|| dict_get_f64(dict, "h"))
            .unwrap_or(DEFAULT_NODE_H_CELLS);
        out.push(FlowchartNode {
            id,
            label,
            shape,
            col,
            row,
            w,
            h,
        });
    }
    Some(out)
}

fn parse_edges(value: &Value) -> Vec<FlowchartEdge> {
    let arr = match value {
        Value::Array(a) => a,
        _ => return Vec::new(),
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr.iter() {
        let Value::Dict(dict) = item else { continue };
        let Some(from) = dict_get_str(dict, "от").or_else(|| dict_get_str(dict, "from")) else {
            continue;
        };
        let Some(to) = dict_get_str(dict, "к").or_else(|| dict_get_str(dict, "to")) else {
            continue;
        };
        let label = dict_get_str(dict, "подпись").or_else(|| dict_get_str(dict, "label"));
        out.push(FlowchartEdge { from, to, label });
    }
    out
}

fn dict_get<'a>(dict: &'a Dict, key: &str) -> Option<&'a Value> {
    dict.get(key).ok()
}

fn dict_get_str(dict: &Dict, key: &str) -> Option<String> {
    match dict_get(dict, key)? {
        Value::Str(s) => Some(s.to_string()),
        Value::Label(l) => Some(l.resolve().to_string()),
        _ => None,
    }
}

fn dict_get_f64(dict: &Dict, key: &str) -> Option<f64> {
    match dict_get(dict, key)? {
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

// ─── Эмиссия DrawingML ───────────────────────────────────────────────────────

/// Геометрический прямоугольник узла, заранее посчитанный в EMU.
struct NodeBox {
    id: String,
    label: String,
    shape: FlowchartShape,
    x: i64,
    y: i64,
    cx: i64,
    cy: i64,
}

impl NodeBox {
    fn cx_center(&self) -> i64 {
        self.x + self.cx / 2
    }
    fn cy_center(&self) -> i64 {
        self.y + self.cy / 2
    }
}

/// Сборка `<w:p>` со встроенным `<w:drawing>` и группой шейпов.
///
/// `drawing_id_seed` — стартовый id для `<wp:docPr id="">` / `<wps:cNvPr id="">`;
/// модуль увеличивает его внутри. Возвращает (xml, использовано_id).
pub fn emit_flowchart_paragraph(spec: &FlowchartSpec, drawing_id_seed: u32) -> (String, u32) {
    let cell_w = (spec.cell_w_cm * EMU_PER_CM as f64) as i64;
    let cell_h = (spec.cell_h_cm * EMU_PER_CM as f64) as i64;

    let mut boxes: Vec<NodeBox> = Vec::with_capacity(spec.nodes.len());
    for n in &spec.nodes {
        let x = (n.col * cell_w as f64) as i64;
        let y = (n.row * cell_h as f64) as i64;
        let cx = (n.w * cell_w as f64) as i64;
        let cy = (n.h * cell_h as f64) as i64;
        boxes.push(NodeBox {
            id: n.id.clone(),
            label: n.label.clone(),
            shape: n.shape,
            x,
            y,
            cx,
            cy,
        });
    }

    // Габариты группы — ограничивающий прямоугольник по всем узлам.
    let (g_cx, g_cy) = bounding_extent(&boxes);

    let mut next_id = drawing_id_seed;
    let mut alloc = || {
        let id = next_id;
        next_id += 1;
        id
    };

    let group_id = alloc();

    let mut buf = String::new();
    buf.push_str("<w:p><w:pPr><w:pStyle w:val=\"FigureBody\"/>");
    buf.push_str("<w:jc w:val=\"center\"/>");
    buf.push_str("</w:pPr><w:r>");

    let _ = write!(
        buf,
        "<w:drawing>\
         <wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
           <wp:extent cx=\"{g_cx}\" cy=\"{g_cy}\"/>\
           <wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>\
           <wp:docPr id=\"{group_id}\" name=\"Flowchart {group_id}\"/>\
           <wp:cNvGraphicFramePr/>\
           <a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
             <a:graphicData uri=\"http://schemas.microsoft.com/office/word/2010/wordprocessingGroup\">\
               <wpg:wgp xmlns:wpg=\"http://schemas.microsoft.com/office/word/2010/wordprocessingGroup\">\
                 <wpg:cNvGrpSpPr/>\
                 <wpg:grpSpPr>\
                   <a:xfrm>\
                     <a:off x=\"0\" y=\"0\"/>\
                     <a:ext cx=\"{g_cx}\" cy=\"{g_cy}\"/>\
                     <a:chOff x=\"0\" y=\"0\"/>\
                     <a:chExt cx=\"{g_cx}\" cy=\"{g_cy}\"/>\
                   </a:xfrm>\
                 </wpg:grpSpPr>"
    );

    for node in &boxes {
        let id = alloc();
        emit_node_shape(&mut buf, node, id);
    }

    for edge in &spec.edges {
        let Some(from_box) = boxes.iter().find(|b| b.id == edge.from) else {
            continue;
        };
        let Some(to_box) = boxes.iter().find(|b| b.id == edge.to) else {
            continue;
        };
        let id = alloc();
        emit_edge_shape(&mut buf, from_box, to_box, id);
        if let Some(label) = &edge.label {
            let id = alloc();
            emit_edge_label(&mut buf, from_box, to_box, label, id);
        }
    }

    buf.push_str("</wpg:wgp></a:graphicData></a:graphic></wp:inline></w:drawing>");
    buf.push_str("</w:r></w:p>");

    (buf, next_id - drawing_id_seed)
}

fn bounding_extent(boxes: &[NodeBox]) -> (i64, i64) {
    let mut max_x = 1i64;
    let mut max_y = 1i64;
    for b in boxes {
        max_x = max_x.max(b.x + b.cx);
        max_y = max_y.max(b.y + b.cy);
    }
    (max_x, max_y)
}

fn emit_node_shape(buf: &mut String, node: &NodeBox, id: u32) {
    let prst = node.shape.ooxml_prst();
    let label = escape_xml(&node.label);
    let (x, y, cx, cy) = (node.x, node.y, node.cx, node.cy);
    let _ = write!(
        buf,
        "<wps:wsp xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\">\
           <wps:cNvPr id=\"{id}\" name=\"Node {id}\"/>\
           <wps:cNvSpPr/>\
           <wps:spPr>\
             <a:xfrm>\
               <a:off x=\"{x}\" y=\"{y}\"/>\
               <a:ext cx=\"{cx}\" cy=\"{cy}\"/>\
             </a:xfrm>\
             <a:prstGeom prst=\"{prst}\"><a:avLst/></a:prstGeom>\
             <a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill>\
             <a:ln w=\"{LINE_WIDTH_EMU}\"><a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill></a:ln>\
           </wps:spPr>\
           <wps:txbx>\
             <w:txbxContent>\
               <w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr>\
                 <w:r><w:rPr><w:sz w:val=\"24\"/><w:szCs w:val=\"24\"/></w:rPr><w:t xml:space=\"preserve\">{label}</w:t></w:r>\
               </w:p>\
             </w:txbxContent>\
           </wps:txbx>\
           <wps:bodyPr anchor=\"ctr\" lIns=\"{TXBX_INSET_EMU}\" tIns=\"{TXBX_INSET_EMU}\" rIns=\"{TXBX_INSET_EMU}\" bIns=\"{TXBX_INSET_EMU}\" wrap=\"square\"/>\
         </wps:wsp>"
    );
}

/// Соединительная стрелка между двумя узлами. Реализована как
/// `prstGeom prst="straightConnector1"` с `tailEnd type="triangle"`.
/// Точки выхода/входа выбираются по доминирующей оси: если центры узлов
/// разнесены сильнее по вертикали — стрелка идёт сверху→снизу/снизу→сверху,
/// иначе слева→справа/справа→слева.
fn emit_edge_shape(buf: &mut String, from: &NodeBox, to: &NodeBox, id: u32) {
    let (x1, y1, x2, y2) = edge_endpoints(from, to);
    let (off_x, off_y, ext_x, ext_y, flip_h, flip_v) = xfrm_for_line(x1, y1, x2, y2);
    let _ = write!(
        buf,
        "<wps:wsp xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\">\
           <wps:cNvPr id=\"{id}\" name=\"Edge {id}\"/>\
           <wps:cNvSpPr/>\
           <wps:spPr>\
             <a:xfrm flipH=\"{flip_h}\" flipV=\"{flip_v}\">\
               <a:off x=\"{off_x}\" y=\"{off_y}\"/>\
               <a:ext cx=\"{ext_x}\" cy=\"{ext_y}\"/>\
             </a:xfrm>\
             <a:prstGeom prst=\"straightConnector1\"><a:avLst/></a:prstGeom>\
             <a:ln w=\"{LINE_WIDTH_EMU}\">\
               <a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill>\
               <a:tailEnd type=\"triangle\"/>\
             </a:ln>\
           </wps:spPr>\
           <wps:bodyPr/>\
         </wps:wsp>"
    );
}

/// Подпись на ребре (типичные «да»/«нет» возле ромба).
fn emit_edge_label(buf: &mut String, from: &NodeBox, to: &NodeBox, label: &str, id: u32) {
    let (x1, y1, x2, y2) = edge_endpoints(from, to);
    let mid_x = (x1 + x2) / 2;
    let mid_y = (y1 + y2) / 2;
    // Маленький прозрачный шейп под центр подписи.
    let cx = (1.6 * EMU_PER_CM as f64) as i64;
    let cy = (0.6 * EMU_PER_CM as f64) as i64;
    let x = mid_x - cx / 2;
    let y = mid_y - cy / 2;
    let label = escape_xml(label);
    let _ = write!(
        buf,
        "<wps:wsp xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\">\
           <wps:cNvPr id=\"{id}\" name=\"EdgeLabel {id}\"/>\
           <wps:cNvSpPr txBox=\"1\"/>\
           <wps:spPr>\
             <a:xfrm>\
               <a:off x=\"{x}\" y=\"{y}\"/>\
               <a:ext cx=\"{cx}\" cy=\"{cy}\"/>\
             </a:xfrm>\
             <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>\
             <a:noFill/>\
             <a:ln><a:noFill/></a:ln>\
           </wps:spPr>\
           <wps:txbx>\
             <w:txbxContent>\
               <w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr>\
                 <w:r><w:rPr><w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/></w:rPr><w:t xml:space=\"preserve\">{label}</w:t></w:r>\
               </w:p>\
             </w:txbxContent>\
           </wps:txbx>\
           <wps:bodyPr anchor=\"ctr\" wrap=\"none\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"/>\
         </wps:wsp>"
    );
}

/// Выбирает точку выхода из `from` и точку входа в `to` так, чтобы
/// стрелка шла «по доминирующей оси» (верт./гориз.).
fn edge_endpoints(from: &NodeBox, to: &NodeBox) -> (i64, i64, i64, i64) {
    let dx = to.cx_center() - from.cx_center();
    let dy = to.cy_center() - from.cy_center();
    if dy.abs() >= dx.abs() {
        // Вертикальная доминанта: выход снизу/сверху, вход сверху/снизу.
        let (y1, y2) = if dy >= 0 {
            (from.y + from.cy, to.y)
        } else {
            (from.y, to.y + to.cy)
        };
        (from.cx_center(), y1, to.cx_center(), y2)
    } else {
        let (x1, x2) = if dx >= 0 {
            (from.x + from.cx, to.x)
        } else {
            (from.x, to.x + to.cx)
        };
        (x1, from.cy_center(), x2, to.cy_center())
    }
}

/// Преобразует пару точек (x1,y1)→(x2,y2) в DrawingML-`a:xfrm`:
/// off — левый верхний угол bounding box, ext — размеры, flipH/flipV —
/// отражения, чтобы направление прямой `straightConnector1` совпало.
fn xfrm_for_line(x1: i64, y1: i64, x2: i64, y2: i64) -> (i64, i64, i64, i64, u8, u8) {
    let off_x = x1.min(x2);
    let off_y = y1.min(y2);
    let ext_x = (x2 - x1).abs().max(1);
    let ext_y = (y2 - y1).abs().max(1);
    let flip_h = u8::from(x2 < x1);
    let flip_v = u8::from(y2 < y1);
    (off_x, off_y, ext_x, ext_y, flip_h, flip_v)
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests;
