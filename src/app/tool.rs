// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The tools that clicks on the page go to. Only one can be on at a time.

/// What a click on the page does, besides turning pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum PickTool {
    #[default]
    None,
    /// Asks about what is in the picture.
    Xray,
    /// Cuts out a character or an object.
    Extract,
    /// Cuts a panel for a card.
    Card,
    /// Collects panels for pictures or a clip.
    Clip,
    /// Cuts panels apart that were taken for one.
    Cut,
    /// Pins a panel.
    Pin,
}

impl PickTool {
    /// The tool after `tool` was switched: on, in place of any other, or off if it was on.
    pub(super) fn switched(self, tool: PickTool) -> PickTool {
        if self == tool { PickTool::None } else { tool }
    }
}

#[cfg(test)]
mod tests {
    use super::PickTool;

    #[test]
    fn one_tool_at_a_time() {
        assert_eq!(PickTool::None.switched(PickTool::Card), PickTool::Card);
        assert_eq!(PickTool::Card.switched(PickTool::Xray), PickTool::Xray);
        assert_eq!(PickTool::Xray.switched(PickTool::Xray), PickTool::None);
    }
}
