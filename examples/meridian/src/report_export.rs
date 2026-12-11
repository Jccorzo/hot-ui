//! Vector SVG Telemetry Report exporter powered by [`plotters`] (`SVGBackend`).
//! Generates a publication-grade multi-series SVG telemetry plot of fleet link margin and battery
//! reserve across all 19 ground beacons on demand.

use plotters::prelude::*;

use crate::model::MissionState;

/// Summary of an exported publication-quality SVG telemetry plot.
#[derive(Clone, Debug)]
pub struct SvgReportSummary {
    pub bytes: usize,
    pub beacon_count: usize,
    pub sector_code: String,
    pub svg_markup: String,
}

/// Renders a crisp 960×420 SVG vector chart of live beacon link margins and battery levels
/// using [`plotters::backend::SVGBackend`].
pub fn generate_telemetry_svg_report(state: &MissionState) -> Result<SvgReportSummary, String> {
    let mut svg_markup = String::with_capacity(16_384);
    {
        let root = SVGBackend::with_string(&mut svg_markup, (960, 420)).into_drawing_area();
        root.fill(&RGBColor(10, 15, 24))
            .map_err(|e| format!("SVG fill error: {e}"))?;

        let n = state.beacons.len().max(1);
        let mut chart = ChartBuilder::on(&root)
            .margin(20)
            .caption(
                format!(
                    "MERIDIAN SPATIAL OS — FLEET LINK MARGIN & POWER ({})",
                    state.active_sector.code()
                ),
                ("sans-serif", 18).into_font().color(&RGBColor(241, 245, 249)),
            )
            .x_label_area_size(32)
            .y_label_area_size(46)
            .build_cartesian_2d(0usize..n, 0.0f64..100.0f64)
            .map_err(|e| format!("Chart build error: {e}"))?;

        chart
            .configure_mesh()
            .light_line_style(RGBColor(26, 38, 56))
            .bold_line_style(RGBColor(36, 52, 76))
            .axis_style(RGBColor(124, 142, 166))
            .x_desc("Beacon Index")
            .y_desc("Battery % / Scaled Margin")
            .draw()
            .map_err(|e| format!("Mesh error: {e}"))?;

        let power_series: Vec<(usize, f64)> = state
            .beacons
            .iter()
            .enumerate()
            .map(|(i, b)| (i, f64::from(b.battery_pct)))
            .collect();
        let margin_series: Vec<(usize, f64)> = state
            .beacons
            .iter()
            .enumerate()
            .map(|(i, b)| (i, (f64::from(b.link_margin_db) * 4.0).clamp(0.0, 100.0)))
            .collect();

        chart
            .draw_series(AreaSeries::new(
                power_series.clone(),
                0.0,
                RGBColor(34, 211, 238).mix(0.22),
            ))
            .map_err(|e| format!("Area series error: {e}"))?;

        chart
            .draw_series(LineSeries::new(power_series, &RGBColor(52, 211, 153)))
            .map_err(|e| format!("Power line error: {e}"))?;

        chart
            .draw_series(LineSeries::new(margin_series, &RGBColor(34, 211, 238)))
            .map_err(|e| format!("Margin line error: {e}"))?;

        root.present()
            .map_err(|e| format!("SVG present error: {e}"))?;
    }

    Ok(SvgReportSummary {
        bytes: svg_markup.len(),
        beacon_count: state.beacons.len(),
        sector_code: state.active_sector.code().to_string(),
        svg_markup,
    })
}
