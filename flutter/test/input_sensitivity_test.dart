import 'package:flutter_hbb/utils/relative_mouse_accumulator.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('scaled fractional mouse deltas accumulate across small steps', () {
    final acc = RelativeMouseAccumulator();
    int totalX = 0;
    int totalY = 0;
    // 25% sensitivity across 12 steps of (1, -1) => exact total (3, -3)
    for (var i = 0; i < 12; i++) {
      final delta = acc.add(1.0 * 0.25, -1.0 * 0.25, maxDelta: 500);
      if (delta != null) {
        totalX += delta.x;
        totalY += delta.y;
      }
    }
    expect(totalX, 3);
    expect(totalY, -3);
  });

  test('200% sensitivity doubles integer deltas without drift', () {
    final acc = RelativeMouseAccumulator();
    final delta = acc.add(3.0 * 2.0, -4.0 * 2.0, maxDelta: 500);
    expect(delta, isNotNull);
    expect(delta!.x, 6);
    expect(delta.y, -8);
  });
}
