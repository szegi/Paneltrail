// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The tools that clicks on the page go to. Only one can be on at a time.

use super::CbzApp;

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
    /// Chooses panels for a clip.
    Clip,
}

impl PickTool {
    /// The tool after `tool` was switched: on, in place of any other, or off if it was on.
    fn switched(self, tool: PickTool) -> PickTool {
        if self == tool { PickTool::None } else { tool }
    }
}

impl CbzApp {
    /// Turns `tool` on, which turns any other off, or turns it off if it was on. Returns
    /// whether it is on now.
    pub(super) fn switch_tool(&mut self, tool: PickTool) -> bool {
        self.pick.tool = self.pick.tool.switched(tool);
        self.pick.tool == tool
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
