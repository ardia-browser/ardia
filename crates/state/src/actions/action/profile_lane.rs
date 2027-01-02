use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileLane {
    List(Option<GroupId>),
    Row,
    Tile,
}
