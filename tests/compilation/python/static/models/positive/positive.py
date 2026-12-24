from decimal import Decimal
from commerce import OrderPatch, OrderKey, Order, OrderSummary
patch = OrderPatch(amount=Decimal('1.20'), memo=None)
key = OrderKey(order_id='o-1')

updated = Order.objects.update(amount=Decimal('1.20'))
projected = Order.objects.into(OrderSummary)
