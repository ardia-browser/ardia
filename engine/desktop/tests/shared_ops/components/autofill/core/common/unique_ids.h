#pragma once
namespace autofill { struct FormData {}; struct LocalFrameToken { int token = 0; bool operator==(const LocalFrameToken&) const = default; }; struct FormGlobalId { int id = 0; }; struct FieldGlobalId { int id = 0; LocalFrameToken frame_token{}; bool operator==(const FieldGlobalId&) const = default; }; }
