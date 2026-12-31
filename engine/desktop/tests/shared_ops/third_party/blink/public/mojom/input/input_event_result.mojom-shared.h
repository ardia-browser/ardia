#pragma once
namespace blink::mojom {
enum class InputEventResultSource { kUnknown };
enum class InputEventResultState { kNotConsumed, kNoConsumerExists, kConsumed };
}
