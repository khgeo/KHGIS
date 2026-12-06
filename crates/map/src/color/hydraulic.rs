//! The hydraulic colour ramps of HEC-RAS's RAS Mapper (US Army Corps of Engineers Hydrologic
//! Engineering Center; a work of the US Government, in the public domain): one per map type it
//! draws (water surface, depth, velocity, Froude, shear stress, arrival time, …), sampled from its
//! Map Surface Fill options and reduced to the fewest stops that reproduce each within about 14
//! levels per channel. Several map types share a ramp there and here. Listed in the Layer Styling
//! pane's Hydraulics (HEC-RAS) group, in RAS Mapper's order; saved by name.

use super::RampKind;
use super::matplotlib::Colormap;

const fn h(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

/// The ramps, in RAS Mapper's order.
#[rustfmt::skip]
pub(super) const HYDRAULIC: &[Colormap] = &[
    Colormap { name: "HEC-RAS Terrain", kind: RampKind::Sequential, stops: &[(0, h(0x87D786)), (31, h(0xF6FB00)), (65, h(0x0E8700)), (75, h(0x308700)), (106, h(0xFAA100)), (143, h(0x8C0200)), (193, h(0x994545)), (221, h(0x888888)), (255, h(0xFBF6F6))] },
    Colormap { name: "HEC-RAS WSE", kind: RampKind::Sequential, stops: &[(0, h(0x68E800)), (34, h(0x048400)), (81, h(0xFDFC00)), (134, h(0xFF8100)), (168, h(0xFF0703)), (211, h(0xFFB8C5)), (255, h(0xFF05FD))] },
    Colormap { name: "HEC-RAS Velocity", kind: RampKind::Sequential, stops: &[(0, h(0x0000A0)), (37, h(0x0509F9)), (81, h(0x92EC8D)), (128, h(0xFFF800)), (218, h(0xF13C00)), (255, h(0x8E0200))] },
    Colormap { name: "HEC-RAS Flow", kind: RampKind::Sequential, stops: &[(0, h(0x01F7FB)), (255, h(0x00018C))] },
    Colormap { name: "HEC-RAS Depth", kind: RampKind::Sequential, stops: &[(0, h(0x01F7FB)), (255, h(0x00018C))] },
    Colormap { name: "HEC-RAS Courant (Velocity/Length)", kind: RampKind::Sequential, stops: &[(0, h(0x1B9B4D)), (28, h(0x75EE6D)), (62, h(0xAFE200)), (118, h(0xFAAE00)), (211, h(0xF42C00)), (255, h(0xD80100))] },
    Colormap { name: "HEC-RAS Courant (Residence Time)", kind: RampKind::Sequential, stops: &[(0, h(0x1B9B4D)), (28, h(0x75EE6D)), (62, h(0xAFE200)), (118, h(0xFAAE00)), (211, h(0xF42C00)), (255, h(0xD80100))] },
    Colormap { name: "HEC-RAS Froude", kind: RampKind::Sequential, stops: &[(0, h(0x1B9B4D)), (28, h(0x75EE6D)), (62, h(0xAFE200)), (118, h(0xFAAE00)), (211, h(0xF42C00)), (255, h(0xD80100))] },
    Colormap { name: "HEC-RAS Shear Stress", kind: RampKind::Sequential, stops: &[(0, h(0xA1F096)), (50, h(0xD6BB7F)), (103, h(0xFFF700)), (159, h(0xF79A0E)), (205, h(0xCF5958)), (255, h(0xFE0202))] },
    Colormap { name: "HEC-RAS D * V", kind: RampKind::Sequential, stops: &[(0, h(0x1420F6)), (22, h(0x397CE5)), (44, h(0x07F6F9)), (56, h(0x34FE93)), (72, h(0x79FC0D)), (96, h(0x8FEE89)), (124, h(0x038100)), (152, h(0xFFF900)), (183, h(0xFF7C00)), (202, h(0xFF0A01)), (230, h(0xFF63B3)), (255, h(0xFF05FC))] },
    Colormap { name: "HEC-RAS D * V^2", kind: RampKind::Sequential, stops: &[(0, h(0x1420F6)), (22, h(0x397CE5)), (44, h(0x07F6F9)), (56, h(0x34FE93)), (72, h(0x79FC0D)), (96, h(0x8FEE89)), (124, h(0x038100)), (152, h(0xFFF900)), (183, h(0xFF7C00)), (202, h(0xFF0A01)), (230, h(0xFF63B3)), (255, h(0xFF05FC))] },
    Colormap { name: "HEC-RAS Energy (Depth)", kind: RampKind::Sequential, stops: &[(0, h(0x8BEA8B)), (255, h(0x016501))] },
    Colormap { name: "HEC-RAS Energy (Elevation)", kind: RampKind::Sequential, stops: &[(0, h(0x68E800)), (34, h(0x048400)), (81, h(0xFDFC00)), (134, h(0xFF8100)), (168, h(0xFF0703)), (211, h(0xFFB8C5)), (255, h(0xFF05FD))] },
    Colormap { name: "HEC-RAS Arrival Time", kind: RampKind::Sequential, stops: &[(0, h(0xF80E0E)), (47, h(0xCE5E59)), (106, h(0xFFB300)), (155, h(0xF4FE0D)), (205, h(0x8BEA8A)), (255, h(0x038203))] },
    Colormap { name: "HEC-RAS Arrival Time (Max)", kind: RampKind::Sequential, stops: &[(0, h(0xF80E0E)), (47, h(0xCE5E59)), (106, h(0xFFB300)), (155, h(0xF4FE0D)), (205, h(0x8BEA8A)), (255, h(0x038203))] },
    Colormap { name: "HEC-RAS Recession", kind: RampKind::Sequential, stops: &[(0, h(0x7ADD7A)), (47, h(0x088400)), (100, h(0xFEFB00)), (159, h(0xF79A0E)), (205, h(0xCF5958)), (255, h(0xFE0202))] },
    Colormap { name: "HEC-RAS Duration", kind: RampKind::Sequential, stops: &[(0, h(0x7ADD7A)), (47, h(0x088400)), (100, h(0xFEFB00)), (159, h(0xF79A0E)), (205, h(0xCF5958)), (255, h(0xFE0202))] },
    Colormap { name: "HEC-RAS Percent Time Inundated", kind: RampKind::Sequential, stops: &[(0, h(0x76DA76)), (37, h(0x01860B)), (81, h(0x01F8FD)), (124, h(0x0202FD)), (168, h(0xFAF905)), (221, h(0xFF8500)), (255, h(0xFF0500))] },
    Colormap { name: "HEC-RAS Stream Power", kind: RampKind::Sequential, stops: &[(0, h(0xA1F096)), (50, h(0xD6BB7F)), (103, h(0xFFF700)), (159, h(0xF79A0E)), (205, h(0xCF5958)), (255, h(0xFE0202))] },
    Colormap { name: "HEC-RAS Wet Cells", kind: RampKind::Sequential, stops: &[(0, h(0x01F7FB)), (255, h(0x00018C))] },
    Colormap { name: "HEC-RAS Cumulative Iterations", kind: RampKind::Sequential, stops: &[(0, h(0x0000A0)), (37, h(0x0509F9)), (81, h(0x92EC8D)), (128, h(0xFFF800)), (218, h(0xF13C00)), (255, h(0x8E0200))] },
    Colormap { name: "HEC-RAS Maximum Water Surface Error", kind: RampKind::Sequential, stops: &[(0, h(0xFFFFFF)), (40, h(0xFFFFFF)), (44, h(0xF7DFDF)), (47, h(0xE28C8C)), (96, h(0xE28C8C)), (103, h(0xF04646)), (146, h(0xF04646)), (152, h(0xFF0000)), (202, h(0xF70000)), (205, h(0xAB0000)), (255, h(0xA00000))] },
    Colormap { name: "HEC-RAS Courant", kind: RampKind::Sequential, stops: &[(0, h(0x0000A0)), (37, h(0x0509F9)), (81, h(0x92EC8D)), (128, h(0xFFF800)), (218, h(0xF13C00)), (255, h(0x8E0200))] },
    Colormap { name: "HEC-RAS Face Velocity Maximum", kind: RampKind::Sequential, stops: &[(0, h(0x0000A0)), (37, h(0x0509F9)), (81, h(0x92EC8D)), (128, h(0xFFF800)), (218, h(0xF13C00)), (255, h(0x8E0200))] },
    Colormap { name: "HEC-RAS Face Velocity Minimum", kind: RampKind::Sequential, stops: &[(0, h(0x0000A0)), (37, h(0x0509F9)), (81, h(0x92EC8D)), (128, h(0xFFF800)), (218, h(0xF13C00)), (255, h(0x8E0200))] },
];
